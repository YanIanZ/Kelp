//! Only run from tools/postgres_qa.sh against its private, disposable socket.
use comfort::adapters::postgres::{PostgresConfig, PostgresStorage};
use comfort::prelude::*;

#[tokio::main(flavor = "current_thread")]
async fn main() -> ComfortResult<()> {
    let dir = std::env::var("PGHOST").expect("private QA socket");
    let suffix = dir
        .strip_prefix("/private/tmp/kelp-pg.")
        .or_else(|| dir.strip_prefix("/tmp/kelp-pg."))
        .expect("QA directory");
    assert!(!suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_alphanumeric()));
    let user = std::env::var("PGUSER").expect("QA user");
    assert!(user
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'));
    let restored = std::env::args().nth(1).as_deref() == Some("restored");
    let database = if restored { "restored" } else { "fresh" };
    let config = PostgresConfig {
        connection_url: format!(
            "host={dir} port=5432 user={user} dbname={database} sslmode=disable"
        ),
        max_concurrency: 4,
        query_timeout_ms: 5000,
    };
    let db = PostgresStorage::connect_and_migrate(config.clone()).await?;
    let a = AccountId::new(1).unwrap();
    let b = AccountId::new(2).unwrap();
    let actor = || StorageActor::Player { account_id: a };
    let key = IdempotencyKey::parse("qa-transfer")?;
    if !restored {
        let other = PostgresStorage::connect_and_migrate(config).await?;
        db.credit(
            StorageActor::System,
            a,
            100,
            IdempotencyKey::parse("qa-open")?,
            "qa",
        )
        .await?;
        let (first, second) = tokio::join!(
            db.transfer(actor(), a, b, 40, key.clone(), "qa"),
            other.transfer(actor(), a, b, 40, key.clone(), "qa")
        );
        assert_ne!(first?.replayed, second?.replayed);
        assert!(db
            .transfer(actor(), a, b, 39, key.clone(), "qa")
            .await
            .is_err());
        assert!(db
            .transfer(
                actor(),
                a,
                b,
                61,
                IdempotencyKey::parse("qa-too-much")?,
                "qa"
            )
            .await
            .is_err());
    }
    assert!(db.transfer(actor(), a, b, 40, key, "qa").await?.replayed);
    assert_eq!(db.balance(a).await?, 60);
    assert_eq!(db.balance(b).await?, 40);
    println!("Comfort ledger verified in {database}");
    Ok(())
}
