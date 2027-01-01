use std::{
    io,
    pin::Pin,
    task::{Context, Poll},
};

use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    sync::watch,
};
use tower::ServiceBuilder;
use tower_lsp_server::{LspService, Server, jsonrpc::Request};

use crate::{backend::Backend, config::Config};

pub async fn serve(input: impl AsyncRead + Unpin, output: impl AsyncWrite, config: Config) {
    let (disconnect, disconnected) = watch::channel(false);
    let (service, socket) = LspService::new(|client| Backend::new(client, config, disconnected));

    // The transport drains active handlers after exit or EOF. Requests awaiting
    // a reply from the departing client must stop before that drain can finish.
    let on_exit = disconnect.clone();
    let service = ServiceBuilder::new()
        .map_request(move |request: Request| {
            if request.method() == "exit" {
                on_exit.send_replace(true);
            }
            request
        })
        .service(service);

    Server::new(ConnectionInput { input, disconnect }, output, socket)
        .serve(service)
        .await;
}

struct ConnectionInput<R> {
    input: R,
    disconnect: watch::Sender<bool>,
}

impl<R: AsyncRead + Unpin> AsyncRead for ConnectionInput<R> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let remaining = buffer.remaining();
        let result = Pin::new(&mut self.input).poll_read(cx, buffer);
        let disconnected = match &result {
            Poll::Ready(Ok(())) => remaining > 0 && buffer.remaining() == remaining,
            Poll::Ready(Err(_)) => true,
            Poll::Pending => false,
        };

        if disconnected {
            self.disconnect.send_replace(true);
        }

        result
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use serde_json::{Value, json};
    use tokio::{
        io::{
            AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader,
            DuplexStream, ReadHalf, WriteHalf,
        },
        task::JoinHandle,
        time::timeout,
    };

    use super::*;

    const WAIT: Duration = Duration::from_secs(5);

    struct TestClient {
        input: BufReader<ReadHalf<DuplexStream>>,
        output: WriteHalf<DuplexStream>,
        server: JoinHandle<()>,
    }

    impl TestClient {
        async fn start(config: Config) -> Self {
            let (client, server) = tokio::io::duplex(4096);
            let (server_input, server_output) = tokio::io::split(server);
            let (input, output) = tokio::io::split(client);
            let server = tokio::spawn(serve(server_input, server_output, config));
            let mut client = Self {
                input: BufReader::new(input),
                output,
                server,
            };

            send(
                &mut client.output,
                json!({"jsonrpc": "2.0", "id": 10, "method": "initialize", "params": {"capabilities": {}}}),
            )
            .await;
            let reply = receive(&mut client.input).await;
            assert_eq!(reply["id"], 10);
            assert!(reply.get("result").is_some());

            send(
                &mut client.output,
                json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}),
            )
            .await;
            client
        }

        async fn wait_for_request(&mut self, method: &str) -> Value {
            timeout(WAIT, async {
                loop {
                    let message = receive(&mut self.input).await;
                    if message["method"] == method {
                        return message["id"].clone();
                    }
                }
            })
            .await
            .expect("server did not request client data")
        }
    }

    async fn send(output: &mut (impl AsyncWrite + Unpin), message: Value) {
        let payload = message.to_string();
        let frame = format!("Content-Length: {}\r\n\r\n{payload}", payload.len());
        output.write_all(frame.as_bytes()).await.unwrap();
    }

    async fn receive(input: &mut (impl AsyncBufRead + Unpin)) -> Value {
        let mut header = String::new();
        timeout(WAIT, input.read_line(&mut header))
            .await
            .expect("server did not send a message")
            .unwrap();
        let length = header
            .trim_end()
            .strip_prefix("Content-Length: ")
            .unwrap()
            .parse()
            .unwrap();
        header.clear();
        input.read_line(&mut header).await.unwrap();
        assert_eq!(header, "\r\n");
        let mut payload = vec![0; length];
        input.read_exact(&mut payload).await.unwrap();
        serde_json::from_slice(&payload).unwrap()
    }

    #[tokio::test]
    async fn exits_on_eof_while_waiting_for_configuration() {
        let mut client = TestClient::start(Config::default()).await;
        client.wait_for_request("workspace/configuration").await;
        client.output.shutdown().await.unwrap();

        timeout(WAIT, &mut client.server)
            .await
            .expect("server kept running after EOF")
            .unwrap();
    }

    #[tokio::test]
    async fn exits_on_notification_while_waiting_for_capability_registration() {
        let directory = tempfile::tempdir().unwrap();
        let stats_path = directory.path().join("stats");
        let mut client = TestClient::start(Config {
            stats_path: stats_path.clone(),
            ..Config::default()
        })
        .await;
        let id = client.wait_for_request("workspace/configuration").await;
        send(
            &mut client.output,
            json!({"jsonrpc": "2.0", "id": id, "result": [{"harper-ls": {"statsPath": stats_path}}]}),
        )
        .await;
        client.wait_for_request("client/registerCapability").await;
        send(
            &mut client.output,
            json!({"jsonrpc": "2.0", "id": 11, "method": "shutdown"}),
        )
        .await;
        let reply = receive(&mut client.input).await;
        assert_eq!(reply["id"], 11);
        assert!(reply.get("result").is_some());
        assert!(stats_path.is_file());
        send(
            &mut client.output,
            json!({"jsonrpc": "2.0", "method": "exit"}),
        )
        .await;

        timeout(WAIT, &mut client.server)
            .await
            .expect("server kept running after exit")
            .unwrap();
    }
}
