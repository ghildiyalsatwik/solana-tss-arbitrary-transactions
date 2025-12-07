// src/main.rs

mod error;
mod serialization;
mod tss;
use base64::Engine;

use axum::{
    extract::State,
    routing::post,
    Json, Router,
};
use rand07::thread_rng;
use serde::{Deserialize, Serialize};
use solana_sdk::{
    pubkey::Pubkey,
    signature::{Keypair, Signer},
    transaction::Transaction,
};
use std::{
    collections::HashMap,
    net::SocketAddr,
    str::FromStr,
    sync::{Arc, Mutex},
};
use tokio::net::TcpListener;
use crate::serialization::Serialize as B58Serialize;
use crate::serialization::{
    AggMessage1,
    SecretAggStepOne,
    PartialSignature
};
use solana_client::rpc_client::RpcClient;


// Shared in-memory storage for signer keypairs (only for this demo)
type SignerStore = Arc<Mutex<HashMap<u8, Arc<Keypair>>>>;
type SecretStore = Arc<Mutex<HashMap<u8, crate::serialization::SecretAggStepOne>>>;




#[derive(Clone)]
struct AppState {
    signers: SignerStore,
    secrets: SecretStore,
}

// ==================
// Request / Response types
// ==================

#[derive(Deserialize)]
struct GenerateRequest {
    signer_id: u8, // 1, 2, ...
}

#[derive(Serialize)]
struct GenerateResponse {
    signer_id: u8,
    public_key: String,
}

#[derive(Deserialize)]
struct AggregateRequest {
    keys: Vec<String>, // base58 Solana pubkeys
}

#[derive(Serialize)]
struct AggregateResponse {
    aggregated_pubkey: String,
}

#[derive(Deserialize)]
struct StepOneRequest {
    signer_id: u8,
}

#[derive(Serialize)]
struct StepOneResponse {
    signer_id: u8,
    public_message: String,
    secret_state: String,
}

#[derive(Deserialize)]
struct StepTwoRequest {
    signer_id: u8,
    tx: String,                     // base64-encoded Transaction
    keys: Vec<String>,              // all signer pubkeys
    first_messages: Vec<String>,    // bs58 AggMessage1 (other parties)
    secret_state: String,           // bs58 SecretAggStepOne (this signer)
}

#[derive(Serialize)]
struct StepTwoResponse {
    signer_id: u8,
    partial_signature: String,      // bs58-encoded PartialSignature
}

#[derive(Deserialize)]
struct FinalSignRequest {
    tx: String,                     // base64 unsigned transaction
    signatures: Vec<String>,        // bs58 partial signatures
    keys: Vec<String>,              // original signer pubkeys (as strings)
}

#[derive(Serialize)]
struct FinalSignResponse {
    tx_signature: String,           // real Solana tx signature after broadcast
}

#[derive(Serialize)]
struct BlockhashResponse {
    blockhash: String,
    last_valid_block_height: u64,
}


// ==================
// Handlers
// ==================

async fn generate(
    State(state): State<AppState>,
    Json(req): Json<GenerateRequest>,
) -> Json<GenerateResponse> {
    let mut rng = thread_rng();
    let keypair = Keypair::generate(&mut rng);

    let public_key = keypair.pubkey().to_string();

    // Store the Keypair *in memory* for this signer_id
    {
        let mut guard = state.signers.lock().unwrap();
        guard.insert(req.signer_id, Arc::new(keypair));

    }

    println!("Generated signer {} with pubkey {}", req.signer_id, public_key);

    Json(GenerateResponse {
        signer_id: req.signer_id,
        public_key,
    })
}

async fn aggregate_keys(
    Json(req): Json<AggregateRequest>,
) -> Json<AggregateResponse> {
    // Convert strings -> Pubkey
    let pubkeys: Vec<Pubkey> = req
        .keys
        .iter()
        .map(|k| Pubkey::from_str(k).expect("invalid pubkey string"))
        .collect();

    // Use the Musig2 key aggregation from tss.rs
    let agg = tss::key_agg(pubkeys, None).expect("key aggregation failed");
    let agg_pubkey = Pubkey::new(&*agg.agg_public_key.to_bytes(true));

    println!("Aggregated public key: {}", agg_pubkey);

    Json(AggregateResponse {
        aggregated_pubkey: agg_pubkey.to_string(),
    })
}

async fn step_one(
    State(state): State<AppState>,
    Json(req): Json<StepOneRequest>,
) -> Json<StepOneResponse> {
    let guard = state.signers.lock().unwrap();
    let keypair_arc = guard.get(&req.signer_id).expect("unknown signer id").clone();
    let keypair = keypair_arc.as_ref();


    // Perform musig2 step one
    let (msg1, secret) = tss::step_one(keypair);

    // Serialize objects as base58 strings
    let public_message_b58 = msg1.serialize_bs58();
    let secret_b58 = secret.serialize_bs58();

    // Store secret for later step_two
    {
        let mut sec_guard = state.secrets.lock().unwrap();
        sec_guard.insert(req.signer_id, secret);
    }

    println!(
        "Signer {} Step-One:\n  Public msg: {}\n  Secret state: {}",
        req.signer_id, public_message_b58, secret_b58
    );

    Json(StepOneResponse {
        signer_id: req.signer_id,
        public_message: public_message_b58,
        secret_state: secret_b58,
    })
}

async fn step_two(
    State(state): State<AppState>,
    Json(req): Json<StepTwoRequest>,
) -> Json<StepTwoResponse> {
    // Load keypair for this signer
    let guard = state.signers.lock().unwrap();
    let keypair_arc = guard.get(&req.signer_id).expect("unknown signer id").clone();
let keypair = keypair_arc.as_ref();
drop(guard);

    // Decode transaction (base64 → bytes → Transaction)
    let tx_bytes = base64::engine::general_purpose::STANDARD
    .decode(&req.tx)
    .expect("invalid base64 tx");
    let tx: Transaction = bincode::deserialize(&tx_bytes)
    .expect("failed to deserialize transaction");


    // Parse all signer pubkeys
    let keys: Vec<Pubkey> = req
        .keys
        .iter()
        .map(|k| Pubkey::from_str(k).expect("invalid pubkey"))
        .collect();

    // Deserialize other parties' public messages
    let first_messages: Vec<AggMessage1> = req
        .first_messages
        .iter()
        .map(|s| AggMessage1::deserialize_bs58(s.as_bytes()).expect("bad AggMessage1"))
        .collect();

    // Deserialize secret state for this signer
    let secret_state =
        SecretAggStepOne::deserialize_bs58(req.secret_state.as_bytes()).expect("bad SecretAggStepOne");

    println!("RUST step_two unsigned tx (hex) = {}", hex::encode(bincode::serialize(&tx).unwrap()));


    let partial = tss::step_two(&keypair, tx, keys, first_messages, secret_state)
        .expect("step_two failed");

    let partial_signature = partial.serialize_bs58();

    println!(
        "Signer {} partial signature: {}",
        req.signer_id, partial_signature
    );

    Json(StepTwoResponse {
        signer_id: req.signer_id,
        partial_signature,
    })
}

async fn finalize(
    Json(req): Json<FinalSignRequest>
) -> Json<FinalSignResponse> {

    // ----------------------------
    // Deserialize original TX
    // ----------------------------
    let tx_bytes = base64::engine::general_purpose::STANDARD
        .decode(&req.tx)
        .expect("invalid base64");
    let mut tx: Transaction = bincode::deserialize(&tx_bytes)
        .expect("invalid tx");

    println!("TX Blockhash from TS = {}", tx.message.recent_blockhash);

    println!("[finalize] tx BEFORE attach sig (hex) = {}", hex::encode(bincode::serialize(&tx).unwrap()));


    // ----------------------------
    // Deserialize partial signatures
    // ----------------------------
    let partials: Vec<PartialSignature> = req.signatures
        .iter()
        .map(|s| PartialSignature::deserialize_bs58(s.as_bytes()).expect("bad partial sig"))
        .collect();

    // ----------------------------
    // Parse pubkeys for key aggregation
    // ----------------------------
    let signer_keys: Vec<Pubkey> = req.keys
        .iter()
        .map(|k| Pubkey::from_str(k).unwrap())
        .collect();

    // ----------------------------
    // Aggregate signatures
    // ----------------------------
    let full_tx = tss::aggregate_and_attach_signature(tx, signer_keys, partials)
        .expect("failed to aggregate");

    println!("TX Blockhash from TS4 = {}", full_tx.message.recent_blockhash);

    // ----------------------------
    // Broadcast to Devnet RPC
    // ----------------------------
    let rpc = RpcClient::new("https://api.devnet.solana.com".to_string());

    println!("RUST RPC Slot: {}", rpc.get_slot().unwrap());
    println!("RUST Latest Blockhash: {:?}", rpc.get_latest_blockhash());

    println!("[finalize] final tx to broadcast (hex) = {}", hex::encode(bincode::serialize(&full_tx).unwrap()));
    println!("[finalize] blockhash inside tx = {}", full_tx.message.recent_blockhash);

    let sig = rpc.send_transaction(&full_tx).expect("send failed");

    println!("Broadcasted Final Tx: {}", sig);

    Json(FinalSignResponse {
        tx_signature: sig.to_string(),
    })
}

async fn get_blockhash() -> Json<BlockhashResponse> {
    let rpc = RpcClient::new("https://api.devnet.solana.com".to_string());

    // 1. Get blockhash
    let blockhash = rpc
        .get_latest_blockhash()
        .expect("failed to fetch blockhash");

    // 2. Get block height (separate call)
    let block_height = rpc
        .get_block_height()
        .expect("failed to fetch block height");

    Json(BlockhashResponse {
        blockhash: blockhash.to_string(),
        // Solana defines "last valid block height" as current_height + 150
        last_valid_block_height: block_height + 150,
    })
}

// ==================
// Bootstrap
// ==================

#[tokio::main]
async fn main() {
    let state = AppState {
        signers: Arc::new(Mutex::new(HashMap::new())),
        secrets: Arc::new(Mutex::new(HashMap::new())), // NEW
    };

    let app = Router::new()
    .route("/generate", post(generate))
    .route("/aggregate_keys", post(aggregate_keys))
    .route("/step_one", post(step_one))   // NEW
    .route("/step_two", post(step_two))
    .route("/finalize", post(finalize))
    .route("/blockhash", post(get_blockhash))
    .with_state(state);

    let addr = SocketAddr::from(([127, 0, 0, 1], 3000));
    println!("🚀 Rust TSS backend running at http://{addr}");

    let listener = TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}