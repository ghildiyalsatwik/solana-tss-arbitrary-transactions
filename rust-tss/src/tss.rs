use crate::error::Error;
use curv::elliptic::curves::{Ed25519, Point};
use multi_party_eddsa::protocols::musig2;
use solana_sdk::pubkey::Pubkey;
use multi_party_eddsa::protocols::ExpandedKeyPair;
use solana_sdk::signature::Keypair;
use solana_sdk::signature::Signer;
use crate::serialization::{AggMessage1, SecretAggStepOne};

pub fn key_agg(
    keys: Vec<Pubkey>,
    key: Option<Pubkey>,
) -> Result<musig2::PublicKeyAgg, Error> {

    let convert = |k: Pubkey| {
        Point::<Ed25519>::from_bytes(&k.to_bytes())
            .map_err(|e| Error::InvalidPoint(format!("{:?}", e)))
    };

    let keys: Vec<_> = keys.into_iter()
        .map(convert)
        .collect::<Result<_, _>>()?;

    let key = key
        .map(convert)
        .unwrap_or_else(|| Ok(keys[0].clone()))?;

    musig2::PublicKeyAgg::key_aggregation_n(keys, &key)
        .ok_or(Error::KeyPairIsNotInKeys)
}

pub fn step_one(keypair: &Keypair) -> (AggMessage1, SecretAggStepOne) {
    let expanded = ExpandedKeyPair::create_from_private_key(keypair.secret().to_bytes());
    let (private_nonces, public_nonces) =
        musig2::generate_partial_nonces(&expanded, None);

    (
        AggMessage1 {
            sender: keypair.pubkey(),
            public_nonces: public_nonces.clone(),
        },
        SecretAggStepOne {
            private_nonces,
            public_nonces,
        },
    )
}