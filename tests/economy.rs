use comfort::prelude::*;
use std::sync::Arc;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn parallel_spend_and_retries() -> ComfortResult<()> {
    let ledger = Arc::new(WalStorage::in_memory());
    let a = AccountId::new(1).unwrap();
    let b = AccountId::new(2).unwrap();
    let actor = |account_id| StorageActor::Player { account_id };
    ledger
        .credit(
            StorageActor::System,
            a,
            100,
            IdempotencyKey::parse("opening")?,
            "fixture",
        )
        .await?;
    assert!(ledger
        .transfer(
            actor(b),
            a,
            b,
            1,
            IdempotencyKey::parse("denied")?,
            "fixture"
        )
        .await
        .is_err());
    let barrier = Arc::new(tokio::sync::Barrier::new(32));
    let mut jobs = vec![];
    for i in 0..32 {
        let db = ledger.clone();
        let gate = barrier.clone();
        let key = IdempotencyKey::parse(format!("purchase-{}", i % 16))?;
        jobs.push(tokio::spawn(async move {
            gate.wait().await;
            db.transfer(actor(a), a, b, 10, key, "fixture").await
        }));
    }
    let (mut commits, mut retries) = (0, 0);
    for job in jobs {
        match job.await.unwrap() {
            Ok(r) if r.replayed => retries += 1,
            Ok(_) => commits += 1,
            Err(_) => {}
        }
    }
    assert_eq!((commits, retries), (10, 10));
    assert_eq!(
        (ledger.balance(a).await?, ledger.balance(b).await?),
        (0, 100)
    );
    Ok(())
}
