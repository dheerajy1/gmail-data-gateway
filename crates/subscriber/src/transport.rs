use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use serde::{Serialize, Serializer};
use serde_json::Value;
use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

// Log target of the transport
const LOG_TARGET: &str = "WsTransport";

// Longest a publish may wait for the gateway to confirm it (SPEC section 8.1)
const PUBLISH_TIMEOUT: Duration = Duration::from_secs(30);

// One message to publish through the gateway websocket
// Every field is borrowed, so building a request copies nothing
// The value is any serializable type, it is written straight into the frame without a json tree in between
pub struct PublishRequest<'a, T: ?Sized> {
    // Topic to publish to
    pub topic: &'a str,

    // Optional message key
    pub key: Option<&'a str>,

    // Message value
    pub value: &'a T,

    // Optional Kafka headers as name and value pairs, such as the retry count
    pub headers: &'a [(&'a str, &'a str)],
}

// Kafka headers as a json object, written straight from the pairs
struct Headers<'a>(&'a [(&'a str, &'a str)]);

impl Serialize for Headers<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.0.iter().copied())
    }
}

// The publish frame as it goes over the socket, every field is borrowed from the request
// Serializing this writes straight into the output text, so no field is cloned and no map is built
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PublishFrame<'a, T: ?Sized> {
    #[serde(rename = "type")]
    kind: &'static str,
    request_id: &'a str,
    topic: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    key: Option<&'a str>,
    value: &'a T,
    #[serde(skip_serializing_if = "Option::is_none")]
    headers: Option<Headers<'a>>,
}

// The acknowledge frame that tells the gateway an event is fully processed
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProcessedFrame<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    correlation_id: &'a str,
}

// Waiting publish, resolved when the gateway answers with the same request id
type Pending = oneshot::Sender<Result<(), String>>;

// Publish and ack channel of one websocket connection
pub struct Transport {
    // Queue of text frames the writer task sends to the socket
    outbound: mpsc::UnboundedSender<String>,

    // Publishes waiting for their gateway answer, keyed by request id
    pending: Mutex<HashMap<String, Pending>>,
}

impl Transport {
    // Creates the transport around the outbound frame queue of a connection
    pub fn new(outbound: mpsc::UnboundedSender<String>) -> Self {
        Self {
            outbound,
            pending: Mutex::new(HashMap::new()),
        }
    }

    // Publishes through the websocket and waits for the matching published or error answer
    pub async fn publish<T: Serialize + ?Sized>(
        &self,
        request: PublishRequest<'_, T>,
    ) -> Result<(), String> {
        self.publish_with_timeout(request, PUBLISH_TIMEOUT).await
    }

    // Same as publish with a chosen wait time, tests use a short one
    pub async fn publish_with_timeout<T: Serialize + ?Sized>(
        &self,
        request: PublishRequest<'_, T>,
        timeout: Duration,
    ) -> Result<(), String> {
        // Transport request id only, not the pipeline correlation id
        let request_id = Uuid::now_v7().to_string();

        // Headers are left out of the frame when there are none
        let frame = serde_json::to_string(&PublishFrame {
            kind: "publish",
            request_id: &request_id,
            topic: request.topic,
            key: request.key,
            value: request.value,
            headers: (!request.headers.is_empty()).then_some(Headers(request.headers)),
        })
        .map_err(|error| error.to_string())?;

        let (sender, receiver) = oneshot::channel();

        self.pending().insert(request_id.clone(), sender);

        tracing::info!(
            target: LOG_TARGET,
            "publish requestId={} topic={} key={}",
            request_id,
            request.topic,
            request.key.unwrap_or("")
        );

        // A closed queue means the socket is gone
        if self.outbound.send(frame).is_err() {
            self.remove_pending(&request_id);

            return Err("WebSocket not open".to_string());
        }

        match tokio::time::timeout(timeout, receiver).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(format!("publish cancelled requestId={request_id}")),
            Err(_) => {
                self.remove_pending(&request_id);

                Err(format!(
                    "publish timeout requestId={request_id} topic={}",
                    request.topic
                ))
            }
        }
    }

    // Handles a published or error answer that carries a request id, true when it was consumed
    pub fn handle_control(&self, message: &Value) -> bool {
        let Some(request_id) = message.get("requestId").and_then(Value::as_str) else {
            return false;
        };

        let Some(sender) = self.remove_pending(request_id) else {
            return false;
        };

        match message.get("type").and_then(Value::as_str) {
            Some("published") => {
                let _ = sender.send(Ok(()));

                true
            }
            Some("error") => {
                let reason = message
                    .get("reason")
                    .and_then(Value::as_str)
                    .or_else(|| message.get("message").and_then(Value::as_str))
                    .unwrap_or("publish error");

                let _ = sender.send(Err(reason.to_string()));

                true
            }
            _ => false,
        }
    }

    // Fails every waiting publish, used when the socket closes
    pub fn reject_all(&self, reason: &str) {
        let drained: Vec<(String, Pending)> = self.pending().drain().collect();

        for (request_id, sender) in drained {
            let _ = sender.send(Err(format!("{reason} requestId={request_id}")));
        }
    }

    // Tells the gateway the event was fully processed so it can commit the offset
    pub fn send_processed(&self, correlation_id: &str) -> Result<(), String> {
        let frame = serde_json::to_string(&ProcessedFrame {
            kind: "processed",
            correlation_id,
        })
        .map_err(|error| error.to_string())?;

        self.outbound
            .send(frame)
            .map_err(|_| "WebSocket not open; cannot send processed ACK".to_string())?;

        tracing::info!(
            target: LOG_TARGET,
            "ACK processed correlationId={correlation_id}"
        );

        Ok(())
    }

    // Locks the waiting publishes, a lock poisoned by a panic is still usable (no unwrap after start-up)
    fn pending(&self) -> MutexGuard<'_, HashMap<String, Pending>> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }

    // Removes and returns the waiting publish for a request id
    fn remove_pending(&self, request_id: &str) -> Option<Pending> {
        self.pending().remove(request_id)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;

    use super::*;

    // Builds a transport and the receiving end of its frame queue
    fn transport() -> (Arc<Transport>, mpsc::UnboundedReceiver<String>) {
        let (outbound, queue) = mpsc::unbounded_channel();

        (Arc::new(Transport::new(outbound)), queue)
    }

    // Reads the next queued frame as json
    async fn next_frame(queue: &mut mpsc::UnboundedReceiver<String>) -> Value {
        let Some(text) = queue.recv().await else {
            panic!("no frame queued");
        };

        let Ok(frame) = serde_json::from_str(&text) else {
            panic!("frame is not json");
        };

        frame
    }

    // Publishes a small value with a key and one header, the value is a plain json value here
    async fn publish_sample(transport: &Transport) -> Result<(), String> {
        transport
            .publish(PublishRequest {
                topic: "topic-1",
                key: Some("key-1"),
                value: &json!({ "a": 1 }),
                headers: &[("x-jobs-retry-count", "1")],
            })
            .await
    }

    // Turns a frame back into a Value, so the tests do not depend on the order of the keys
    fn parse(frame: &str) -> Value {
        let Ok(value) = serde_json::from_str(frame) else {
            panic!("frame is not json");
        };

        value
    }

    // A publish without key and headers leaves both out of the frame
    #[test]
    fn publish_frame_leaves_out_a_missing_key_and_empty_headers() {
        let value = json!({ "a": 1 });

        let Ok(frame) = serde_json::to_string(&PublishFrame {
            kind: "publish",
            request_id: "req-1",
            topic: "topic-1",
            key: None,
            value: &value,
            headers: None,
        }) else {
            panic!("frame should serialize");
        };

        assert_eq!(
            parse(&frame),
            json!({
                "type": "publish",
                "requestId": "req-1",
                "topic": "topic-1",
                "value": { "a": 1 },
            })
        );
    }

    // A publish with a key and headers carries both
    #[test]
    fn publish_frame_carries_the_key_and_headers() {
        let value = json!([1, 2]);

        let Ok(frame) = serde_json::to_string(&PublishFrame {
            kind: "publish",
            request_id: "req-2",
            topic: "topic-2",
            key: Some("key-2"),
            value: &value,
            headers: Some(Headers(&[("x-jobs-retry-count", "1")])),
        }) else {
            panic!("frame should serialize");
        };

        assert_eq!(
            parse(&frame),
            json!({
                "type": "publish",
                "requestId": "req-2",
                "topic": "topic-2",
                "key": "key-2",
                "value": [1, 2],
                "headers": { "x-jobs-retry-count": "1" },
            })
        );
    }

    // A typed value is written into the frame without building a json tree first
    #[test]
    fn publish_frame_writes_a_typed_value() {
        #[derive(Serialize)]
        struct Sample<'a> {
            name: &'a str,
            count: u32,
        }

        let Ok(frame) = serde_json::to_string(&PublishFrame {
            kind: "publish",
            request_id: "req-3",
            topic: "topic-3",
            key: None,
            value: &Sample {
                name: "x",
                count: 2,
            },
            headers: None,
        }) else {
            panic!("frame should serialize");
        };

        assert_eq!(parse(&frame)["value"], json!({ "name": "x", "count": 2 }));
    }

    // The acknowledge frame names the correlation id
    #[test]
    fn processed_frame_names_the_correlation_id() {
        let Ok(frame) = serde_json::to_string(&ProcessedFrame {
            kind: "processed",
            correlation_id: "corr-1",
        }) else {
            panic!("frame should serialize");
        };

        assert_eq!(
            parse(&frame),
            json!({ "type": "processed", "correlationId": "corr-1" })
        );
    }

    // A publish frame carries type, request id, topic, key, value and headers, and a published answer resolves it
    #[tokio::test]
    async fn publish_sends_frame_and_resolves_on_published() {
        let (transport, mut queue) = transport();
        let sender = Arc::clone(&transport);

        let task = tokio::spawn(async move { publish_sample(&sender).await });

        let frame = next_frame(&mut queue).await;

        assert_eq!(frame["type"], "publish");
        assert_eq!(frame["topic"], "topic-1");
        assert_eq!(frame["key"], "key-1");
        assert_eq!(frame["value"], json!({ "a": 1 }));
        assert_eq!(frame["headers"], json!({ "x-jobs-retry-count": "1" }));

        let consumed = transport.handle_control(&json!({
            "type": "published",
            "requestId": frame["requestId"],
        }));

        assert!(consumed);
        assert_eq!(task.await.ok(), Some(Ok(())));
    }

    // An error answer resolves the publish with the reason, or the message when there is no reason
    #[tokio::test]
    async fn error_answer_resolves_with_reason() {
        for answer_key in ["reason", "message"] {
            let (transport, mut queue) = transport();
            let sender = Arc::clone(&transport);

            let task = tokio::spawn(async move { publish_sample(&sender).await });

            let frame = next_frame(&mut queue).await;

            transport.handle_control(&json!({
                "type": "error",
                "requestId": frame["requestId"],
                answer_key: "no way",
            }));

            assert_eq!(task.await.ok(), Some(Err("no way".to_string())));
        }
    }

    // An answer with an unknown request id is not consumed
    #[test]
    fn unknown_request_id_is_not_consumed() {
        let (transport, _queue) = transport();

        assert!(!transport.handle_control(&json!({ "type": "published", "requestId": "x" })));
        assert!(!transport.handle_control(&json!({ "type": "published" })));
    }

    // A closed queue fails the publish at once
    #[tokio::test]
    async fn closed_queue_fails_the_publish() {
        let (transport, queue) = transport();

        drop(queue);

        let result = publish_sample(&transport).await;

        assert_eq!(result, Err("WebSocket not open".to_string()));
    }

    // A publish without an answer times out and its pending entry is removed
    #[tokio::test]
    async fn publish_times_out_without_an_answer() {
        let (transport, _queue) = transport();

        let result = transport
            .publish_with_timeout(
                PublishRequest {
                    topic: "topic-1",
                    key: None,
                    value: &json!(1),
                    headers: &[],
                },
                Duration::from_millis(30),
            )
            .await;

        let Err(reason) = result else {
            panic!("publish should time out");
        };

        assert!(reason.starts_with("publish timeout requestId="));
        assert!(transport.pending().is_empty());
    }

    // Closing the socket fails every waiting publish
    #[tokio::test]
    async fn reject_all_fails_waiting_publishes() {
        let (transport, mut queue) = transport();
        let sender = Arc::clone(&transport);

        let task = tokio::spawn(async move { publish_sample(&sender).await });

        next_frame(&mut queue).await;

        transport.reject_all("WebSocket closed");

        let Ok(Err(reason)) = task.await else {
            panic!("publish should fail");
        };

        assert!(reason.starts_with("WebSocket closed requestId="));
    }

    // The processed acknowledgement frame carries the correlation id
    #[tokio::test]
    async fn send_processed_queues_the_ack_frame() {
        let (transport, mut queue) = transport();

        assert_eq!(transport.send_processed("corr-1"), Ok(()));

        let frame = next_frame(&mut queue).await;

        assert_eq!(
            frame,
            json!({ "type": "processed", "correlationId": "corr-1" })
        );
    }

    // The acknowledgement fails when the socket is gone
    #[test]
    fn send_processed_fails_when_the_queue_is_closed() {
        let (transport, queue) = transport();

        drop(queue);

        assert!(transport.send_processed("corr-1").is_err());
    }

    // A lock poisoned by a panicking thread is still usable
    #[test]
    fn poisoned_lock_is_still_usable() {
        let (transport, _queue) = transport();
        let other = Arc::clone(&transport);

        let panicked = std::thread::spawn(move || {
            let _guard = other.pending.lock();

            panic!("poison the lock on purpose");
        })
        .join();

        assert!(panicked.is_err());
        assert!(transport.pending.is_poisoned());
        assert!(!transport.handle_control(&json!({ "type": "published", "requestId": "x" })));
        assert!(transport.pending().is_empty());
    }
}
