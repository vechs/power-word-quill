//! Share only concurrent, identical immutable-object reads on this operator.
//! The caller still rechecks its own grant after receiving the verified bytes.
use super::{ApiResult, Bytes, unavailable};
use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard},
};
use tokio::sync::broadcast;

// The object key includes the upload UUID, offset and expected SHA-256. A
// conflicting manifest length must never join another request's verification.
type Key = (String, u64);
type Active = HashMap<Key, broadcast::Sender<Option<Bytes>>>;

#[derive(Default)]
pub(in crate::media) struct Reads(Mutex<Active>);

struct Fetch<'a> {
    reads: &'a Reads,
    key: &'a Key,
}

impl Drop for Fetch<'_> {
    fn drop(&mut self) {
        // Also runs when the leading client disconnects or times out. The
        // channel closes without a message and waiting callers can take over.
        self.reads.lock().remove(self.key);
    }
}

impl Reads {
    fn lock(&self) -> MutexGuard<'_, Active> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(super) async fn read(
        &self,
        key: &Key,
        load: impl Future<Output = ApiResult<Bytes>>,
    ) -> ApiResult<Bytes> {
        let send = loop {
            let mut receive = {
                let mut active = self.lock();
                if let Some(existing) = active.get(key) {
                    existing.subscribe()
                } else {
                    let (sender, _) = broadcast::channel(1);
                    active.insert(key.clone(), sender.clone());
                    break sender;
                }
            };
            if let Ok(result) = receive.recv().await {
                return result.ok_or_else(unavailable);
            }
        };
        let fetch = Fetch { reads: self, key };
        let result = load.await;
        drop(fetch); // Later requests must always consult storage again.
        let _ = send.send(result.as_ref().ok().cloned());
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::poll;
    use std::future::pending;

    #[tokio::test]
    async fn one_result_only_for_the_same_key_length_and_active_read() {
        let reads = Reads::default();
        let upload = super::super::Uuid::new_v4();
        let object = |digest: &str| super::super::key(upload, 0, digest);
        let key = (object(&"a".repeat(64)), 1);
        let other_key = (object(&"b".repeat(64)), 1);
        let short_key = (key.0.clone(), 0);
        let first = reads.read(&key, async {
            tokio::task::yield_now().await;
            Ok(Bytes::from_static(b"x"))
        });
        let (first, other, different, shorter) = tokio::join!(
            biased;
            first,
            reads.read(&key, async { panic!("duplicated in-flight fetch") }),
            reads.read(&other_key, async { Ok(Bytes::from_static(b"y")) }),
            reads.read(&short_key, async { Err(unavailable()) }),
        );
        assert_eq!(first.expect("first"), other.expect("other"));
        assert_eq!(different.expect("independent").as_ref(), b"y");
        assert!(shorter.is_err());
        assert!(reads.lock().is_empty());
        assert!(
            reads
                .read(&key, async { Err(unavailable()) })
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn cancellation_releases_the_slot_and_a_waiter_retries() {
        let reads = Reads::default();
        let key = ("recording".to_string(), 1);
        let mut first = Box::pin(reads.read(&key, pending()));
        assert!(poll!(&mut first).is_pending());
        let mut next = Box::pin(reads.read(&key, async { Ok(Bytes::from_static(b"y")) }));
        assert!(poll!(&mut next).is_pending());
        drop(first);
        assert_eq!(next.await.expect("new leader").as_ref(), b"y");
        assert!(reads.lock().is_empty());
    }

    #[tokio::test]
    async fn failure_is_shared_but_a_new_request_can_recover() {
        let reads = Reads::default();
        let key = ("recording".to_string(), 1);
        let (first, second) = tokio::join!(
            biased;
            reads.read(&key, async {
                tokio::task::yield_now().await;
                Err(unavailable())
            }),
            reads.read(&key, async { panic!("duplicated failed fetch") }),
        );
        assert!(first.is_err() && second.is_err());
        assert!(reads.lock().is_empty());
        assert!(reads.read(&key, async { Ok(Bytes::new()) }).await.is_ok());
    }
}
