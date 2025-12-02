import axios from "axios";
import {
  clusterApiUrl,
  Connection,
  LAMPORTS_PER_SOL,
  PublicKey,
} from "@solana/web3.js";

type GenerateResponse = {
  signer_id: number;
  public_key: string;
};

type AggregateResponse = {
  aggregated_pubkey: string;
};

type StepOneResponse = {
    signer_id: number;
    public_message: string;
    secret_state: string;
  };

const BASE_URL = "http://127.0.0.1:3000";

async function main() {
  console.log("🔑 Generating keypairs for signer 1 and 2...");

  const signer1 = await generate(1);
  console.log("Signer 1 pubkey:", signer1.public_key);

  const signer2 = await generate(2);
  console.log("Signer 2 pubkey:", signer2.public_key);

  console.log("🧮 Aggregating keys...");
  const agg = await aggregateKeys([signer1.public_key, signer2.public_key]);
  console.log("Aggregated pubkey:", agg.aggregated_pubkey);

  console.log("💧 Requesting airdrop on devnet...");
  const sig = await airdropTo(agg.aggregated_pubkey, 0.5);
  console.log("Airdrop signature:", sig);

  console.log("🔑 Step 1 (nonce commitments)...");

const step1_1 = await stepOne(1);
console.log("Signer 1 Public Msg:", step1_1.public_message);
console.log("Signer 1 Secret   :", step1_1.secret_state);

const step1_2 = await stepOne(2);
console.log("Signer 2 Public Msg:", step1_2.public_message);
console.log("Signer 2 Secret   :", step1_2.secret_state);

// Save them for later use in step two
const secret1 = step1_1.secret_state;
const secret2 = step1_2.secret_state;
}

async function stepOne(signerId: number): Promise<StepOneResponse> {
    const { data } = await axios.post<StepOneResponse>(
      `${BASE_URL}/step_one`,
      { signer_id: signerId }
    );
    return data;
  }

async function generate(signerId: number): Promise<GenerateResponse> {
  const { data } = await axios.post<GenerateResponse>(`${BASE_URL}/generate`, {
    signer_id: signerId,
  });
  return data;
}

async function aggregateKeys(keys: string[]): Promise<AggregateResponse> {
  const { data } = await axios.post<AggregateResponse>(
    `${BASE_URL}/aggregate_keys`,
    { keys }
  );
  return data;
}

async function airdropTo(pubkeyStr: string, sol: number): Promise<string> {
  const connection = new Connection(clusterApiUrl("devnet"), "confirmed");
  const pubkey = new PublicKey(pubkeyStr);

  const signature = await connection.requestAirdrop(
    pubkey,
    sol * LAMPORTS_PER_SOL
  );

  const latestBlockhash = await connection.getLatestBlockhash();
  await connection.confirmTransaction(
    {
      signature,
      ...latestBlockhash,
    },
    "confirmed"
  );

  return signature;
}

main().catch((err) => {
  console.error("Failed to run script:", err);
  process.exit(1);
});