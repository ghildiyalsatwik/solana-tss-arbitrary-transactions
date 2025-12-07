import axios from "axios";
import {
  clusterApiUrl,
  Connection,
  LAMPORTS_PER_SOL,
  PublicKey,
  SystemProgram,
  Transaction,
} from "@solana/web3.js";
import bs58 from "bs58";
import {
    getAssociatedTokenAddress,
    createTransferCheckedInstruction,
    TOKEN_2022_PROGRAM_ID
  } from "@solana/spl-token";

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

type StepTwoResponse = {
  signer_id: number;
  partial_signature: string;
};

type FinalSignResponse = {
    tx_signature: string;
  };

const BASE_URL = "http://127.0.0.1:3000";

async function main() {
  console.log("🔑 Generating keypairs for signer 1 and 2...");

  const signer1 = await generate(1);
  const signer2 = await generate(2);

  console.log("Signer 1 pubkey:", signer1.public_key);
  console.log("Signer 2 pubkey:", signer2.public_key);

  console.log("🧮 Aggregating keys...");
  const agg = await aggregateKeys([signer1.public_key, signer2.public_key]);
  const aggregatedPubkey = new PublicKey(agg.aggregated_pubkey);

  console.log("Aggregated pubkey:", aggregatedPubkey.toBase58());

//   console.log("💧 Requesting airdrop on devnet...");
//   const sig = await airdropTo(aggregatedPubkey.toBase58(), 0.5);
//   console.log("Airdrop signature:", sig);

console.log("💰 FUND REQUIRED");
console.log("Send **0.1 SOL** to the aggregated public key:");
console.log(`➡️  ${aggregatedPubkey.toBase58()}`);
console.log("");

await waitForKeypress("After funding, type Y and press Enter to continue: ");
console.log("Continuing...\n");


  // ----------------------------------------
  // STEP 1 FOR BOTH SIGNERS
  // ----------------------------------------
  console.log("🔑 Step 1 (nonce commitments)...");

  const step1_1 = await stepOne(1);
  const step1_2 = await stepOne(2);

  console.log("Signer 1 Public Msg:", step1_1.public_message);
  console.log("Signer 1 Secret   :", step1_1.secret_state);

  console.log("Signer 2 Public Msg:", step1_2.public_message);
  console.log("Signer 2 Secret   :", step1_2.secret_state);

  // Save for Step 2
  const firstMessages = [step1_1.public_message, step1_2.public_message];

  const secretStates = [step1_1.secret_state, step1_2.secret_state];

  // ----------------------------------------
  // BUILD UNSIGNED TRANSACTION (0.25 SOL)
  // ----------------------------------------
  console.log("🧱 Building transaction (0.25 SOL)...");

  const RPC_URL = "https://api.devnet.solana.com";

  const connection = new Connection(RPC_URL, "confirmed");

  console.log(
    "TS Devnet Slot:",
    await connection.getSlot()
  );
  
  console.log(
    "TS Latest Blockhash:",
    await connection.getLatestBlockhash()
  );
  
  //const recent = await connection.getLatestBlockhash();

  async function getBlockhash() {
    const { data } = await axios.post("http://127.0.0.1:3000/blockhash");
    return data;  // { blockhash, last_valid_block_height }
  }
  
  const bh = await getBlockhash();
  console.log("Server Blockhash:", bh.blockhash);
  console.log("Server Last Valid Height:", bh.last_valid_block_height);
  
//   const tx = new Transaction({
//     feePayer: aggregatedPubkey,
//     recentBlockhash: bh.blockhash,
//   });

//   const unsignedBytes = tx.serialize({ requireAllSignatures: false });
//     console.log("TS unsigned tx (hex):", Buffer.from(unsignedBytes).toString("hex"));

//   console.log("Attached blochash: ", tx.recentBlockhash);

//   tx.add(
//     SystemProgram.transfer({
//       fromPubkey: aggregatedPubkey,
//       toPubkey: new PublicKey("D6cjkmS61Ar8UGFCCsq7QSH8y35WWy28vwYAJKNK6EXC"),
//       lamports: 0.015 * LAMPORTS_PER_SOL,
//     })
//   );

const tx = await buildSplTransferTx({
    rpcUrl: "https://api.devnet.solana.com",
    mint: "44nwZGywSpAUCJ1X8QJJXm7Wjf8aq2Ff9Ht1cuRjrRuq",
    from: aggregatedPubkey.toBase58(),
    to: "D6cjkmS61Ar8UGFCCsq7QSH8y35WWy28vwYAJKNK6EXC",
    amount: 1,           // 5 tokens (human readable)
    decimals: 9,         // <-- put your mint decimals
    feePayer: aggregatedPubkey.toBase58(),
    recentBlockhash: bh.blockhash,
  });

  tx.feePayer = aggregatedPubkey;


  // Base64-encode unsigned tx
  const txBase64 = tx.serialize({ requireAllSignatures: false }).toString("base64");

  console.log("Unsigned Tx (base64):", txBase64);

  // ----------------------------------------
  // STEP TWO (PARTIAL SIGNATURES)
  // ----------------------------------------
  console.log("✍️ Step 2 (partial signing)...");

  const partial1 = await stepTwo(
    1,
    txBase64,
    [signer1.public_key as string, signer2.public_key as string],
    [firstMessages[1]] as string[],
    secretStates[0] as string
  );

  console.log("Signer 1 Partial Signature:", partial1.partial_signature);

  const partial2 = await stepTwo(
    2,
    txBase64,
    [signer1.public_key as string, signer2.public_key as string],
    [firstMessages[0]] as string[],
    secretStates[1] as string
  );

  console.log("Signer 2 Partial Signature:", partial2.partial_signature);

  console.log("🎉 Partial signing complete.");

  const final = await finalizeTx(
    txBase64,
    [partial1.partial_signature, partial2.partial_signature],
    [signer1.public_key, signer2.public_key]
  );
  
  console.log("🚀 Final Tx Signature:", final.tx_signature);
}

// ----------------------
// API call wrappers
// ----------------------

async function stepOne(signerId: number): Promise<StepOneResponse> {
  const { data } = await axios.post<StepOneResponse>(`${BASE_URL}/step_one`, {
    signer_id: signerId,
  });
  return data;
}

async function stepTwo(
  signerId: number,
  txBase64: string,
  keys: string[],
  firstMessages: string[],
  secretState: string
): Promise<StepTwoResponse> {
  const { data } = await axios.post<StepTwoResponse>(`${BASE_URL}/step_two`, {
    signer_id: signerId,
    tx: txBase64,
    keys,
    first_messages: firstMessages,
    secret_state: secretState,
  });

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

async function finalizeTx(
    txBase64: string,
    partialSigs: string[],
    keys: string[]
  ): Promise<FinalSignResponse> {
    const { data } = await axios.post<FinalSignResponse>(
      `${BASE_URL}/finalize`,
      {
        tx: txBase64,
        signatures: partialSigs,
        keys
      }
    );
    return data;
  }

  function waitForKeypress(prompt: string): Promise<void> {
    return new Promise((resolve) => {
      process.stdout.write(prompt);
      process.stdin.resume();
      process.stdin.once("data", () => resolve());
    });
  }

  async function buildSplTransferTx(params: {
    rpcUrl: string;
    mint: string;
    from: string;
    to: string;
    amount: number;     // human readable (ex: 1.23)
    decimals: number;   // mint decimals
    feePayer: string;
    recentBlockhash: string;
  }) {
    const {
      rpcUrl, mint, from, to, amount,
      decimals, feePayer, recentBlockhash
    } = params;
  
    const connection = new Connection(rpcUrl, "confirmed");
  
    const mintPk = new PublicKey(mint);
    const fromPk = new PublicKey(from);
    const toPk = new PublicKey(to);
    const feePayerPk = new PublicKey(feePayer);
  
    // -----------------------------------
    // 1. Resolve ATAs
    // -----------------------------------
    const fromATA = await getAssociatedTokenAddress(mintPk, fromPk, false, TOKEN_2022_PROGRAM_ID);
    const toATA = await getAssociatedTokenAddress(mintPk, toPk, false, TOKEN_2022_PROGRAM_ID);
  
    // -----------------------------------
    // 2. Build SPL transfer instruction
    // -----------------------------------
    const amountInBaseUnits = BigInt(
      Math.round(amount * 10 ** decimals)
    );
  
    const ix = createTransferCheckedInstruction(
      fromATA,        // source token account
      mintPk,         // token mint
      toATA,          // destination token account
      fromPk,         // owner
      amountInBaseUnits,
      decimals,
      [],
      TOKEN_2022_PROGRAM_ID
    );
  
    // -----------------------------------
    // 3. Build transaction
    // -----------------------------------
    const tx = new Transaction({
      feePayer: feePayerPk,
      recentBlockhash
    }).add(ix);
  
    return tx;
  }
  

main().catch((err) => {
  console.error("Failed to run script:", err);
  process.exit(1);
});