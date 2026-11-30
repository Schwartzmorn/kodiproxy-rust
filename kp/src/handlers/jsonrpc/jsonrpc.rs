/// Trait to implement to override a jsonrpc method
///
/// The method [add_overloader](crate::jsonrpc::JsonrpcHandler::add_overloader()) must be used to
/// register the overloader
#[async_trait::async_trait]
pub trait JsonrpcOverloader: Sync + Send {
    async fn handle(
        &self,
        parts: hyper::http::request::Parts,
        json_request: JRPCQuery,
        handler: &JsonrpcHandler,
    ) -> Result<JRPCResponse, router::RouterError>;
}

/// Builder for [JsonrpcHandler](crate::jsonrpc::JsonrpcHandler)
pub struct JsonrpcHandlerBuilder {
    authority: String,
    scheme: String,
    overloaders: std::collections::HashMap<String, Box<dyn JsonrpcOverloader>>,
    path: String,
}

/// Sub router dedicated to jsonrpc queries
///
/// Dispatches the different methods to [JsonrpcOverloader](crate::jsonrpc::JsonrpcOverloader) if
/// one is registered to the method, otherwise forwards the query to the actual jsonrpc server
pub struct JsonrpcHandler {
    client: reqwest::Client,
    scheme: String,
    authority: String,
    overloaders: std::collections::HashMap<String, Box<dyn JsonrpcOverloader>>,
    path: String,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct JRPCQuery {
    jsonrpc: Option<String>,
    method: String,
    params: Option<serde_json::Value>,
    id: Option<serde_json::Value>,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct JRPCResponse {
    jsonrpc: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<serde_json::Value>,
    id: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<JRPCError>,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct JRPCError {
    code: i32,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    data: Option<serde_json::Value>,
}

impl JRPCQuery {
    pub fn params(&self) -> Option<&serde_json::Value> {
        self.params.as_ref()
    }
    pub fn id(&self) -> Option<serde_json::Value> {
        self.id.to_owned()
    }
    pub fn method(&self) -> &String {
        &self.method
    }
    pub fn new(
        method: String,
        params: Option<serde_json::Value>,
        id: Option<serde_json::Value>,
    ) -> JRPCQuery {
        JRPCQuery {
            jsonrpc: Some(String::from("2.0")),
            method,
            params,
            id,
        }
    }
}

impl JRPCResponse {
    pub fn new(result: Option<serde_json::Value>, id: Option<serde_json::Value>) -> JRPCResponse {
        JRPCResponse {
            jsonrpc: Some(String::from("2.0")),
            result: Some(result.unwrap_or(serde_json::Value::Null)),
            id,
            error: None,
        }
    }

    fn from_router_error(
        error: router::RouterError,
        id: Option<serde_json::Value>,
    ) -> JRPCResponse {
        let (code, message) = match error {
            router::RouterError::InvalidRequest(message) => (-32602, message),
            router::RouterError::ForwardingError(message)
            | router::RouterError::HandlerError(_, message) => (-32603, message),
            router::RouterError::MethodNotAllowed => (-32600, String::from("Method not allowed")),
            router::RouterError::NotFound => (-32601, String::from("Method not found")),
        };

        JRPCResponse {
            jsonrpc: Some(String::from("2.0")),
            result: None,
            id,
            error: Some(JRPCError {
                code,
                message,
                data: None,
            }),
        }
    }

    pub fn result(&self) -> &Option<serde_json::Value> {
        &self.result
    }

    pub fn has_error(&self) -> bool {
        self.error.is_some()
    }
}

impl JsonrpcHandlerBuilder {
    /// Gives the full url (optionally the path) to target
    pub fn with_url(mut self, url: &str) -> JsonrpcHandlerBuilder {
        let (scheme, authority, path) = router::parse_url(url);

        self.scheme = scheme;
        self.authority = authority;
        if let Some(path) = path {
            self.path = path;
        }

        self
    }

    /// Adds an overloader
    pub fn add_overloader(
        mut self,
        jrpc_method: &str,
        overloader: Box<dyn JsonrpcOverloader>,
    ) -> JsonrpcHandlerBuilder {
        self.overloaders.insert(jrpc_method.to_owned(), overloader);
        self
    }

    /// Builds the [JsonrpcHandler](crate::jsonrpc::JsonrpcHandler)
    pub fn build(self) -> Box<JsonrpcHandler> {
        Box::from(JsonrpcHandler {
            client: crate::reqwest_client(),
            scheme: self.scheme,
            authority: self.authority,
            overloaders: self.overloaders,
            path: self.path,
        })
    }
}

impl JsonrpcHandler {
    pub fn builder() -> JsonrpcHandlerBuilder {
        JsonrpcHandlerBuilder {
            authority: String::from("127.0.0.1:8080"),
            scheme: String::from("http"),
            overloaders: std::collections::HashMap::new(),
            path: String::from("/jsonrpc"),
        }
    }

    /// Forwards the request to the actual jsonrpc server
    pub async fn forward(
        &self,
        parts: hyper::http::request::Parts,
        body: hyper::body::Bytes,
    ) -> Result<hyper::Response<axum::body::Body>, router::RouterError> {
        let url = format!("{}://{}{}", self.scheme, self.authority, self.path);

        log::trace!("Sending {:?}", body);

        let mut headers = parts.headers;
        // Headers from another request may have a stale content length.
        headers.remove(http::header::CONTENT_LENGTH);
        headers.insert(
            http::header::CONTENT_LENGTH,
            http::HeaderValue::from_str(&body.len().to_string()).expect("Valid content length"),
        );

        let response = self
            .client
            .request(parts.method, url)
            .version(parts.version)
            .headers(headers)
            .body(body)
            .send()
            .await
            .map_err(|err| JsonrpcHandler::f_err("Error while forwarding jsonrpc request", &err))?;

        let status = response.status();
        let version = response.version();
        let headers = response.headers().clone();
        let body = response.bytes().await.map_err(|err| {
            JsonrpcHandler::f_err("Error while reading forwarded jsonrpc response", &err)
        })?;

        let mut response_builder = hyper::Response::builder().status(status).version(version);
        response_builder.headers_mut().unwrap().extend(headers);
        response_builder
            .body(axum::body::Body::from(body))
            .map_err(|err| {
                JsonrpcHandler::f_err("Error while building forwarded jsonrpc response", &err)
            })
    }

    pub async fn forward_jrpc(
        &self,
        parts: hyper::http::request::Parts,
        query: JRPCQuery,
    ) -> Result<JRPCResponse, router::RouterError> {
        let body = hyper::body::Bytes::from(serde_json::to_string(&query).unwrap());
        let result = self.forward(parts, body).await?;
        // TODO: better error handling
        let body = result.into_body();

        let body = axum::body::to_bytes(body, usize::MAX)
            .await
            .map_err(|e| JsonrpcHandler::h_err("Could not read body of jsonrpc response", &e))?;

        let body_str = String::from_utf8(body.to_vec())
            .map_err(|e| JsonrpcHandler::h_err("Jsonrpc response body is not valid utf-8", &e))?;

        let json: JRPCResponse = serde_json::from_str(body_str.as_str())
            .map_err(|e| JsonrpcHandler::h_err("Jsonrpc response body is not valid json", &e))?;

        Ok(json)
    }

    fn f_err<T: std::fmt::Display>(msg: &str, err: &T) -> router::RouterError {
        let msg = format!("{}: [{}]", msg, err);
        log::warn!("{}", msg);
        router::ForwardingError(msg)
    }

    fn h_err<T: std::fmt::Display>(msg: &str, err: &T) -> router::RouterError {
        let msg = format!("{}: [{}]", msg, err);
        router::InvalidRequest(msg)
    }
}

impl JsonrpcHandler {
    pub fn get_router(self: Box<Self>) -> axum::Router {
        let path = self.path.split('?').next().unwrap_or(&self.path).to_owned();
        let handler: std::sync::Arc<Self> = self.into();
        axum::Router::new()
            .route(&path, axum::routing::any(handle_axum))
            .route_layer(tower_http::timeout::TimeoutLayer::with_status_code(
                http::StatusCode::REQUEST_TIMEOUT,
                std::time::Duration::from_secs(10),
            ))
            .with_state(handler)
    }

    pub async fn handle(
        &self,
        request: hyper::Request<axum::body::Body>,
    ) -> Result<hyper::Response<axum::body::Body>, router::RouterError> {
        let (parts, body) = request.into_parts();
        let body = axum::body::to_bytes(body, usize::MAX)
            .await
            .map_err(|e| JsonrpcHandler::h_err("Could not read body of jsonrpc request", &e))?;

        let body_str = String::from_utf8(body.to_vec())
            .map_err(|e| JsonrpcHandler::h_err("Jsonrpc request body is not valid utf-8", &e))?;

        if parts.method == hyper::Method::POST {
            let json: JRPCQuery = serde_json::from_str(body_str.as_str())
                .map_err(|e| JsonrpcHandler::h_err("Jsonrpc request body is not valid json", &e))?;

            if let Some(overloader) = self.overloaders.get(json.method()) {
                log::info!("Overloading method '{}'", json.method());
                let id = json.id();
                let (response, status) = match overloader.handle(parts, json, self).await {
                    Ok(response) => (response, http::StatusCode::OK),
                    Err(error) => (
                        JRPCResponse::from_router_error(error, id),
                        http::StatusCode::INTERNAL_SERVER_ERROR,
                    ),
                };
                return Ok(hyper::Response::builder()
                    .status(status)
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        serde_json::to_string(&response).unwrap(),
                    ))
                    .expect("Cannot fail"));
            } else {
                log::debug!("Forwarding method '{}'", json.method());
            }
        }
        // when in doubt, forward
        self.forward(parts, body).await
    }

    fn error(error: router::RouterError) -> hyper::Response<axum::body::Body> {
        let (status, message) = match error {
            router::RouterError::ForwardingError(message) => (502, message),
            router::RouterError::HandlerError(status, message) => (status, message),
            router::RouterError::InvalidRequest(message) => (400, message),
            router::RouterError::MethodNotAllowed => (405, String::from("Method Not Allowed")),
            router::RouterError::NotFound => (404, String::from("Not Found")),
        };

        hyper::Response::builder()
            .status(status)
            .header("content-type", "text/plain")
            .body(axum::body::Body::from(message))
            .unwrap()
    }
}

async fn handle_axum(
    axum::extract::State(handler): axum::extract::State<std::sync::Arc<JsonrpcHandler>>,
    request: hyper::Request<axum::body::Body>,
) -> hyper::Response<axum::body::Body> {
    handler
        .handle(request)
        .await
        .unwrap_or_else(JsonrpcHandler::error)
}

#[cfg(test)]
mod tests {
    use crate::handlers::jsonrpc::JsonrpcOverloader;
    use test_log::test;
    use tower::ServiceExt;

    struct MockOverloader {}

    #[async_trait::async_trait]
    impl JsonrpcOverloader for MockOverloader {
        async fn handle(
            &self,
            _parts: hyper::http::request::Parts,
            _body: crate::handlers::jsonrpc::JRPCQuery,
            _handler: &super::JsonrpcHandler,
        ) -> Result<super::JRPCResponse, router::RouterError> {
            Ok(super::JRPCResponse::new(None, Some(serde_json::json!(1))))
        }
    }

    struct ErrorOverloader {}

    #[async_trait::async_trait]
    impl JsonrpcOverloader for ErrorOverloader {
        async fn handle(
            &self,
            _parts: hyper::http::request::Parts,
            _body: crate::handlers::jsonrpc::JRPCQuery,
            _handler: &super::JsonrpcHandler,
        ) -> Result<super::JRPCResponse, router::RouterError> {
            Err(router::RouterError::InvalidRequest(String::from(
                "Invalid volume parameter",
            )))
        }
    }

    #[test(tokio::test)]
    async fn it_returns_upstream_jsonrpc_errors() {
        let mock_server: wiremock::MockServer = wiremock::MockServer::start().await;

        wiremock::Mock::given(wiremock::matchers::method("POST"))
            .and(wiremock::matchers::path("/jsonrpc"))
            .respond_with(wiremock::ResponseTemplate::new(200).set_body_bytes(
                r#"{"jsonrpc":"2.0","error":{"code":-32601,"message":"Method not found"},"id":1}"#,
            ))
            .mount(&mock_server)
            .await;

        let jrpc = crate::handlers::jsonrpc::JsonrpcHandler::builder()
            .with_url(&mock_server.uri())
            .build();

        let req = hyper::Request::builder()
            .uri("/jsonrpc")
            .method("POST")
            .body(axum::body::Body::from(r#"{"method":"Not.Found"}"#))
            .unwrap();

        let (parts, body) = jrpc.handle(req).await.unwrap().into_parts();

        assert_eq!(200, parts.status);

        let body = String::from_utf8(
            axum::body::to_bytes(body, usize::MAX)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();

        assert_eq!(
            r#"{"jsonrpc":"2.0","error":{"code":-32601,"message":"Method not found"},"id":1}"#,
            body
        );
    }

    #[test(tokio::test)]
    async fn it_forwards_content_length_for_the_forwarded_body() {
        let mock_server: wiremock::MockServer = wiremock::MockServer::start().await;

        wiremock::Mock::given(wiremock::matchers::method("POST"))
            .and(wiremock::matchers::header("content-length", "7"))
            .and(wiremock::matchers::body_string("payload"))
            .respond_with(wiremock::ResponseTemplate::new(200))
            .mount(&mock_server)
            .await;

        let jrpc = crate::handlers::jsonrpc::JsonrpcHandler::builder()
            .with_url(&mock_server.uri())
            .build();
        let request = hyper::Request::builder()
            .method("POST")
            .header(http::header::CONTENT_LENGTH, "999")
            .body(axum::body::Body::empty())
            .unwrap();
        let (parts, _) = request.into_parts();

        let response = jrpc
            .forward(parts, hyper::body::Bytes::from_static(b"payload"))
            .await
            .unwrap();

        assert_eq!(http::StatusCode::OK, response.status());
    }

    #[test(tokio::test)]
    async fn it_returns_errors() {
        let jrpc = crate::handlers::jsonrpc::JsonrpcHandler::builder().build();

        let req = hyper::Request::builder()
            .uri("/jsonrpc")
            .method("POST")
            .body(axum::body::Body::from(r#"invalidjson"#))
            .unwrap();

        let error = jrpc.handle(req).await.unwrap_err();

        match error {
            router::RouterError::InvalidRequest(msg) => {
                assert!(msg.starts_with("Jsonrpc request body is not valid json"))
            }
            _ => panic!("Wrong type of error"),
        }
    }

    #[test(tokio::test)]
    async fn it_forwards_to_overloader() {
        let jrpc = crate::handlers::jsonrpc::JsonrpcHandler::builder()
            .add_overloader("A.Method", Box::from(MockOverloader {}))
            .build();

        let req = hyper::Request::builder()
            .uri("/jsonrpc")
            .method("POST")
            .body(axum::body::Body::from(
                r#"{"method":"A.Method","params":{"akey":"a value"}}"#,
            ))
            .unwrap();

        let (parts, body) = jrpc.handle(req).await.unwrap().into_parts();

        assert_eq!(200, parts.status);

        let body = String::from_utf8(
            axum::body::to_bytes(body, usize::MAX)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();

        assert_eq!(r#"{"jsonrpc":"2.0","result":null,"id":1}"#, body);
    }

    #[test(tokio::test)]
    async fn it_serves_requests_through_axum() {
        let handler = crate::handlers::jsonrpc::JsonrpcHandler::builder()
            .add_overloader("A.Method", Box::from(MockOverloader {}))
            .build();
        let router = handler.get_router();
        let request = hyper::Request::builder()
            .uri("/jsonrpc")
            .method("POST")
            .body(axum::body::Body::from(
                r#"{"method":"A.Method","params":{"key":"value"}}"#,
            ))
            .unwrap();

        let response = router.oneshot(request).await.unwrap();
        assert_eq!(200, response.status());

        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_eq!(r#"{"jsonrpc":"2.0","result":null,"id":1}"#, body);
    }

    #[test(tokio::test)]
    async fn it_returns_overloader_errors_as_jsonrpc_errors() {
        let handler = crate::handlers::jsonrpc::JsonrpcHandler::builder()
            .add_overloader("A.Method", Box::from(ErrorOverloader {}))
            .build();
        let router = handler.get_router();
        let request = hyper::Request::builder()
            .uri("/jsonrpc")
            .method("POST")
            .body(axum::body::Body::from(
                r#"{"jsonrpc":"2.0","method":"A.Method","id":42}"#,
            ))
            .unwrap();

        let response = router.oneshot(request).await.unwrap();
        assert_eq!(500, response.status());
        assert_eq!(
            Some("application/json"),
            response
                .headers()
                .get(http::header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
        );

        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let response: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            serde_json::json!({
                "jsonrpc": "2.0",
                "error": {
                    "code": -32602,
                    "message": "Invalid volume parameter"
                },
                "id": 42
            }),
            response
        );
    }

    #[test(tokio::test)]
    async fn it_forwards_jrpc() {
        let mock_server: wiremock::MockServer = wiremock::MockServer::start().await;

        wiremock::Mock::given(wiremock::matchers::method("POST"))
            .and(wiremock::matchers::path("/jsonrpc"))
            .and(wiremock::matchers::body_string(
                r#"{"jsonrpc":"2.0","method":"a.method","params":{"akey":"a value"},"id":42}"#,
            ))
            .respond_with(
                wiremock::ResponseTemplate::new(200)
                    .set_body_bytes(r#"{"result":{"res":"a result"}}"#),
            )
            .mount(&mock_server)
            .await;

        let jrpc = crate::handlers::jsonrpc::JsonrpcHandler::builder()
            .with_url(&mock_server.uri())
            .build();

        let req = hyper::Request::builder()
            .uri("/jsonrpc")
            .method("POST")
            .body(axum::body::Body::empty())
            .unwrap();

        let (parts, _) = req.into_parts();

        let query = super::JRPCQuery::new(
            String::from("a.method"),
            Some(serde_json::json!({"akey": "a value"})),
            Some(serde_json::json!(42)),
        );

        let res = jrpc.forward_jrpc(parts, query).await.unwrap();
        let res = res.result().to_owned().unwrap();

        assert_eq!(serde_json::json!({"res":"a result"}), res);
    }
}
