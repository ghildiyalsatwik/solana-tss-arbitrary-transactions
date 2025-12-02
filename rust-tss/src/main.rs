// src/main.rs

mod error;
mod serialization;
mod tss;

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
};
use std::{
    collections::HashMap,
    net::SocketAddr,
    str::FromStr,
    sync::{Arc, Mutex},
};
use tokio::net::TcpListener;
use crate::serialization::Serialize as B58Serialize;


// Shared in-memory storage for signer keypairs (only for this demo)
type SignerStore = Arc<Mutex<HashMap<u8, Keypair>>>;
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
        guard.insert(req.signer_id, keypair);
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
    let keypair = guard.get(&req.signer_id).expect("unknown signer id");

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
    .with_state(state);

    let addr = SocketAddr::from(([127, 0, 0, 1], 3000));
    println!("🚀 Rust TSS backend running at http://{addr}");

    let listener = TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}