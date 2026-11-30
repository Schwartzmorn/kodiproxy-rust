pub struct JRPCGetSystemProperties {}

pub struct JRPCShutdown {
    avreceiver: std::sync::Arc<dyn crate::avreceiver::AVReceiverInterface>,
}

impl JRPCGetSystemProperties {
    #[allow(clippy::new_ret_no_self)]
    pub fn new() -> Box<dyn crate::handlers::jsonrpc::JsonrpcOverloader> {
        Box::new(JRPCGetSystemProperties {})
    }
}

impl JRPCShutdown {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(
        avreceiver: std::sync::Arc<dyn crate::avreceiver::AVReceiverInterface>,
    ) -> Box<dyn crate::handlers::jsonrpc::JsonrpcOverloader> {
        Box::new(JRPCShutdown { avreceiver })
    }
}

#[async_trait::async_trait]
impl crate::handlers::jsonrpc::JsonrpcOverloader for JRPCGetSystemProperties {
    async fn handle(
        &self,
        _parts: hyper::http::request::Parts,
        json_request: super::jsonrpc::JRPCQuery,
        _handler: &super::jsonrpc::JsonrpcHandler,
    ) -> Result<super::jsonrpc::JRPCResponse, router::RouterError> {
        if let Some(serde_json::Value::Object(params)) = json_request.params()
            && let Some(serde_json::Value::Array(properties)) = params.get("properties")
        {
            let mut result = serde_json::Map::<String, serde_json::Value>::new();
            for value in properties {
                if let serde_json::Value::String(property) = value {
                    result.insert(
                        property.to_owned(),
                        serde_json::Value::from(property == "canreboot"),
                    );
                }
            }
            return Ok(crate::handlers::jsonrpc::JRPCResponse::new(
                Some(serde_json::Value::Object(result)),
                json_request.id(),
            ));
        }
        Err(router::InvalidRequest(String::from(
            "Invalid properties parameter",
        )))
    }
}

#[async_trait::async_trait]
impl crate::handlers::jsonrpc::JsonrpcOverloader for JRPCShutdown {
    async fn handle(
        &self,
        parts: hyper::http::request::Parts,
        json_request: super::jsonrpc::JRPCQuery,
        handler: &super::jsonrpc::JsonrpcHandler,
    ) -> Result<super::jsonrpc::JRPCResponse, router::RouterError> {
        let kodi_request = super::jsonrpc::JRPCQuery::new(
            String::from("Addons.ExecuteAddon"),
            Some(serde_json::json!({
                "addonid": "script.cec-control",
                "params": { "command": "off" }
            })),
            json_request.id().or(Some(serde_json::json!(1))),
        );
        let (_av_power, kodi_result) = futures::join!(
            self.avreceiver.set_power(false),
            handler.forward_jrpc(parts, kodi_request)
        );
        let kodi_response = kodi_result?;
        if kodi_response.has_error() {
            return Err(router::HandlerError(
                502,
                "Kodi failed to switch off display".to_string(),
            ));
        }
        Ok(crate::handlers::jsonrpc::JRPCResponse::new(
            None,
            json_request.id(),
        ))
    }
}

#[cfg(test)]
mod test {
    use test_log::test;
    use wiremock::{
        Mock, MockServer, ResponseTemplate,
        matchers::{body_json, method, path},
    };

    #[rstest::fixture]
    fn parts() -> http::request::Parts {
        let (parts, _) = hyper::Request::builder()
            .method("POST")
            .uri("https://localhost:8080/jsonrpc")
            .body(axum::body::Body::empty())
            .unwrap()
            .into_parts();
        parts
    }

    #[rstest::rstest]
    #[test(tokio::test)]
    async fn it_responds_to_system_properties(parts: http::request::Parts) {
        let jrpc_handler = crate::handlers::jsonrpc::JsonrpcHandler::builder().build();

        let jrpc = super::JRPCGetSystemProperties::new();

        let request = crate::handlers::jsonrpc::JRPCQuery::new(
            String::from("System.GetProperties"),
            Some(serde_json::json!({
                "properties": ["canshutdown", "cansuspend", "canhibernate", "canreboot"]
            })),
            Some(serde_json::json!(42)),
        );

        let result = jrpc
            .handle(parts, request, jrpc_handler.as_ref())
            .await
            .unwrap();

        let result = result.result().to_owned().unwrap();
        assert_eq!(
            serde_json::json!({
                "canshutdown": false,
                "cansuspend": false,
                "canhibernate": false,
                "canreboot": true
            }),
            result
        );
    }

    #[rstest::rstest]
    #[test(tokio::test)]
    async fn it_shuts_down_the_receiver_and_the_tv(parts: http::request::Parts) {
        let mock_server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/jsonrpc"))
            .and(body_json(serde_json::json!({
                "jsonrpc": "2.0",
                "method": "Addons.ExecuteAddon",
                "params": {
                    "addonid": "script.cec-control",
                    "params": { "command": "off" }
                },
                "id": 42
            })))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "jsonrpc": "2.0",
                "result": "OK",
                "id": 42
            })))
            .expect(1)
            .mount(&mock_server)
            .await;
        let jrpc_handler = crate::handlers::jsonrpc::JsonrpcHandler::builder()
            .with_url(&format!("{}/jsonrpc", mock_server.uri()))
            .build();

        let mut mock_receiver = crate::avreceiver::MockAVReceiver::new();
        mock_receiver
            .expect_set_power()
            .with(mockall::predicate::eq(false))
            .times(1)
            .returning(|_| false);
        let mock_receiver = std::sync::Arc::new(mock_receiver);

        let jrpc = super::JRPCShutdown::new(mock_receiver);

        let request = crate::handlers::jsonrpc::JRPCQuery::new(
            String::from("Application.Quit"),
            None,
            Some(serde_json::json!(42)),
        );

        jrpc.handle(parts, request, jrpc_handler.as_ref())
            .await
            .unwrap();
    }
}
