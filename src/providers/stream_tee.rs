use std::{
    pin::Pin,
    task::{Context, Poll},
};

use bytes::Bytes;
use futures_util::Stream;
use serde::Deserialize;
use serde_json::Value;

const DONE_PAYLOAD: &str = "[DONE]";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct Usage {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Completed {
    pub text: String,
    pub usage: Option<Usage>,
}

pub struct SseTee<S, F> {
    inner: S,
    buffer: Vec<u8>,
    text: String,
    usage: Option<Usage>,
    on_complete: Option<F>,
}

impl<S, F> SseTee<S, F>
where
    F: FnOnce(Completed),
{
    pub fn new(inner: S, on_complete: F) -> Self {
        Self {
            inner,
            buffer: Vec::new(),
            text: String::new(),
            usage: None,
            on_complete: Some(on_complete),
        }
    }

    fn ingest(&mut self, chunk: &[u8]) {
        self.buffer.extend_from_slice(chunk);
        while let Some(position) = self.buffer.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = self.buffer.drain(..=position).collect();
            let line = String::from_utf8_lossy(&line);
            self.handle_line(line.trim_end());
        }
    }

    fn handle_line(&mut self, line: &str) {
        let Some(payload) = line.strip_prefix("data:").map(str::trim_start) else {
            return;
        };
        if payload == DONE_PAYLOAD {
            self.finish();
            return;
        }
        let Ok(event) = serde_json::from_str::<Value>(payload) else {
            return;
        };
        if let Some(content) = event["choices"][0]["delta"]["content"].as_str() {
            self.text.push_str(content);
        }
        if let Ok(usage) = serde_json::from_value::<Usage>(event["usage"].clone()) {
            self.usage = Some(usage);
        }
    }

    fn finish(&mut self) {
        if let Some(on_complete) = self.on_complete.take() {
            on_complete(Completed {
                text: std::mem::take(&mut self.text),
                usage: self.usage.take(),
            });
        }
    }
}

impl<S, E, F> Stream for SseTee<S, F>
where
    S: Stream<Item = Result<Bytes, E>> + Unpin,
    F: FnOnce(Completed) + Unpin,
{
    type Item = Result<Bytes, E>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        match Pin::new(&mut this.inner).poll_next(cx) {
            Poll::Ready(Some(Ok(chunk))) => {
                this.ingest(&chunk);
                Poll::Ready(Some(Ok(chunk)))
            }
            other => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use futures_util::{stream, StreamExt};

    use super::*;

    type Outcome = Arc<Mutex<Option<Completed>>>;

    async fn tee(chunks: Vec<&'static str>) -> (Vec<Bytes>, Outcome) {
        let outcome: Outcome = Arc::new(Mutex::new(None));
        let sink = Arc::clone(&outcome);
        let upstream = stream::iter(
            chunks
                .into_iter()
                .map(|chunk| Ok::<_, String>(Bytes::from_static(chunk.as_bytes()))),
        );
        let forwarded = SseTee::new(upstream, move |completed| {
            *sink.lock().unwrap() = Some(completed);
        })
        .map(|item| item.unwrap())
        .collect::<Vec<_>>()
        .await;
        (forwarded, outcome)
    }

    const EVENT_HELLO: &str = "data: {\"choices\":[{\"delta\":{\"content\":\"Hel\"}}]}\n\n";
    const EVENT_WORLD: &str = "data: {\"choices\":[{\"delta\":{\"content\":\"lo\"}}]}\n\n";
    const EVENT_USAGE: &str = "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":2,\"total_tokens\":5}}\n\n";

    #[tokio::test]
    async fn forwards_chunks_unchanged_and_completes_on_done() {
        let (forwarded, outcome) = tee(vec![
            EVENT_HELLO,
            EVENT_WORLD,
            EVENT_USAGE,
            "data: [DONE]\n\n",
        ])
        .await;

        assert_eq!(forwarded.len(), 4);
        assert_eq!(forwarded[0], Bytes::from_static(EVENT_HELLO.as_bytes()));
        assert_eq!(
            outcome.lock().unwrap().take(),
            Some(Completed {
                text: "Hello".into(),
                usage: Some(Usage {
                    prompt_tokens: 3,
                    completion_tokens: 2,
                    total_tokens: 5,
                }),
            })
        );
    }

    #[tokio::test]
    async fn reassembles_events_split_across_chunks() {
        let (_, outcome) = tee(vec![
            "data: {\"choices\":[{\"delta\":{\"content\":\"Hi",
            "\"}}]}\n\ndata: [DONE]\n\n",
        ])
        .await;

        assert_eq!(
            outcome
                .lock()
                .unwrap()
                .take()
                .map(|completed| completed.text),
            Some("Hi".to_owned())
        );
    }

    #[tokio::test]
    async fn does_not_complete_without_done() {
        let (_, outcome) = tee(vec![EVENT_HELLO, EVENT_WORLD]).await;

        assert!(outcome.lock().unwrap().is_none());
    }

    #[tokio::test]
    async fn ignores_comments_and_malformed_events() {
        let (_, outcome) = tee(vec![
            ": keep-alive\n\n",
            "data: not-json\n\n",
            EVENT_HELLO,
            "data: [DONE]\n\n",
        ])
        .await;

        let completed = outcome.lock().unwrap().take().unwrap();
        assert_eq!(completed.text, "Hel");
        assert_eq!(completed.usage, None);
    }
}
