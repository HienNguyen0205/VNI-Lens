//! Integration tests for the sidecar HTTP client against a mock sidecar (wiremock),
//! plus the rate limiter / cache / retry stack on top of it.

use std::sync::Arc;
use std::time::Duration;

use vni_copilot_core::{CoreError, ErrorCode, MarketDataProvider, Priority};
use vni_copilot_data::{CacheTtl, RateLimiter, ResilientProvider, RetryConfig, SidecarClient};
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const TOKEN: &str = "secret-token";

fn quote_body() -> serde_json::Value {
    serde_json::json!({
        "data": [{
            "symbol": "VCB", "name": "Vietcombank", "exchange": "HOSE",
            "price": 93200.0, "change": 1200.0, "changePct": 1.3, "volume": 1234500,
            "value": 114000000000.0, "referencePrice": 92000.0, "ceiling": 98400.0, "floor": 85600.0,
            "updatedAt": "2026-12-18T03:00:00Z", "isIndex": false
        }],
        "meta": {"source": "fhsc", "fetchedAt": "2026-12-18T03:00:00Z", "stale": false, "demo": false, "note": null}
    })
}

fn client(server: &MockServer) -> SidecarClient {
    SidecarClient::new(server.uri(), TOKEN).unwrap()
}

#[tokio::test]
async fn quotes_sends_token_and_symbols_and_parses_envelope() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/quote"))
        .and(query_param("symbols", "VCB,BID"))
        .and(header("X-Sidecar-Token", TOKEN))
        .respond_with(ResponseTemplate::new(200).set_body_json(quote_body()))
        .expect(1)
        .mount(&server)
        .await;

    let env = client(&server)
        .quotes(&["VCB".into(), "BID".into()])
        .await
        .unwrap();
    assert_eq!(env.data[0].symbol, "VCB");
    assert_eq!(env.data[0].price, 93_200.0);
    assert_eq!(env.meta.source, "fhsc");
    assert!(!env.meta.demo);
}

#[tokio::test]
async fn all_endpoints_hit_expected_paths() {
    let server = MockServer::start().await;
    let empty_env = serde_json::json!({
        "data": null,
        "meta": {"source": "demo", "fetchedAt": "2026-12-18T03:00:00Z", "stale": false, "demo": true}
    });
    for (method_name, path_str) in [
        ("GET", "/ohlcv"),
        ("GET", "/orderbook"),
        ("GET", "/financials"),
        ("GET", "/news"),
        ("GET", "/market/breadth"),
        ("GET", "/market/foreign-flow"),
        ("GET", "/market/sectors"),
        ("GET", "/market/overview"),
        ("GET", "/symbols"),
    ] {
        let mut resp = ResponseTemplate::new(200).set_body_json(empty_env.clone());
        if path_str == "/market/breadth" {
            resp = ResponseTemplate::new(500);
        }
        Mock::given(method(method_name))
            .and(path(path_str))
            .respond_with(resp)
            .expect(1)
            .mount(&server)
            .await;
    }
    let c = client(&server);
    let err = c.ohlcv("VCB", "1D", 10).await.unwrap_err();
    assert_eq!(
        err.code(),
        ErrorCode::Parse,
        "null data must be a parse error, not a panic"
    );
    assert!(c.order_book("VCB").await.is_err());
    assert!(c.financials("VCB").await.is_err());
    assert!(c.news("VCB", 5).await.is_err());
    assert!(c.breadth().await.is_err());
    assert!(c.foreign_flow().await.is_err());
    assert!(c.sectors().await.is_err());
    assert!(c.overview().await.is_err());
    assert!(c.search_symbols("vcb").await.is_err());
}

#[tokio::test]
async fn views_wire_query_params() {
    let server = MockServer::start().await;
    let empty_env = serde_json::json!({
        "data": null,
        "meta": {"source": "demo", "fetchedAt": "2026-12-18T03:00:00Z", "stale": false, "demo": true}
    });
    Mock::given(method("GET"))
        .and(path("/ohlcv"))
        .and(query_param("symbol", "HPG"))
        .and(query_param("interval", "1W"))
        .and(query_param("limit", "30"))
        .respond_with(ResponseTemplate::new(200).set_body_json(empty_env.clone()))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/news"))
        .and(query_param("symbol", "HPG"))
        .and(query_param("limit", "7"))
        .respond_with(ResponseTemplate::new(200).set_body_json(empty_env.clone()))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/symbols"))
        .and(query_param("q", "ngan hang"))
        .respond_with(ResponseTemplate::new(200).set_body_json(empty_env.clone()))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/financials"))
        .and(query_param("symbol", "HPG"))
        .and(header("X-Sidecar-Token", TOKEN))
        .respond_with(ResponseTemplate::new(200).set_body_json(empty_env))
        .expect(1)
        .mount(&server)
        .await;

    let c = client(&server);
    let _ = c.ohlcv("HPG", "1W", 30).await;
    let _ = c.news("HPG", 7).await;
    let _ = c.search_symbols("ngan hang").await;
    let _ = c.financials("HPG").await;
}

#[tokio::test]
async fn health_is_unauthenticated_and_parsed() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/health"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "status": "ok", "version": "0.1.0", "demo": true, "activeSource": "demo",
            "sources": [{"id": "demo", "configured": true, "preferred": true}],
            "vnstockVersion": null, "notes": ["Dữ liệu mô phỏng"], "serverTime": "2026-12-18T03:00:00Z"
        })))
        .mount(&server)
        .await;
    let h = client(&server).health().await.unwrap();
    assert!(h.demo);
    assert_eq!(h.active_source, "demo");
    assert_eq!(h.sources.len(), 1);
}

#[tokio::test]
async fn json_error_body_is_mapped_with_retry_after() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/quote"))
        .respond_with(
            ResponseTemplate::new(429)
                .insert_header("Retry-After", "7")
                .set_body_json(serde_json::json!({
                    "error": {"code": "RATE_LIMITED", "message": "quá nhanh", "retryable": true}
                })),
        )
        .mount(&server)
        .await;
    let err = client(&server).quotes(&["VCB".into()]).await.unwrap_err();
    match &err {
        CoreError::Sidecar {
            code,
            message,
            retryable,
            retry_after,
        } => {
            assert_eq!(code, "RATE_LIMITED");
            assert_eq!(message, "quá nhanh");
            assert!(retryable);
            assert_eq!(*retry_after, Some(Duration::from_secs(7)));
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert_eq!(err.code(), ErrorCode::RateLimited);
    assert!(err.is_retryable());
}

#[tokio::test]
async fn no_source_keys_is_not_retryable_and_shows_vietnamese_hint() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/quote"))
        .respond_with(ResponseTemplate::new(503).set_body_json(serde_json::json!({
            "error": {"code": "NO_SOURCE_KEYS", "message": "missing keys", "retryable": false}
        })))
        .mount(&server)
        .await;
    let err = client(&server).quotes(&["VCB".into()]).await.unwrap_err();
    assert_eq!(err.code(), ErrorCode::NoSource);
    assert!(!err.is_retryable());
    assert!(err.user_message().contains("Cài đặt"));
}

#[tokio::test]
async fn non_json_errors_fall_back_by_status() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/quote"))
        .respond_with(ResponseTemplate::new(401).set_body_string("nope"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/market/breadth"))
        .respond_with(ResponseTemplate::new(502).set_body_string("<html>bad gateway</html>"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/market/sectors"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    let c = client(&server);
    assert_eq!(
        c.quotes(&["VCB".into()]).await.unwrap_err().code(),
        ErrorCode::Unauthorized
    );
    let upstream = c.breadth().await.unwrap_err();
    assert_eq!(upstream.code(), ErrorCode::Upstream);
    assert!(upstream.is_retryable());
    assert_eq!(c.sectors().await.unwrap_err().code(), ErrorCode::NotFound);
}

#[tokio::test]
async fn unreachable_sidecar_is_a_retryable_transport_error() {
    // `.invalid` never resolves; Windows reports closed local ports as timeouts, so
    // accept either transport failure category here (both are retryable).
    let c = SidecarClient::with_timeout(
        "http://vni-copilot-sidecar.invalid:59999",
        TOKEN,
        Duration::from_millis(800),
    )
    .unwrap();
    let err = c.quotes(&["VCB".into()]).await.unwrap_err();
    assert!(
        matches!(
            err.code(),
            ErrorCode::SidecarUnavailable | ErrorCode::Timeout
        ),
        "got {:?}",
        err.code()
    );
    assert!(err.is_retryable());
    assert!(err.user_message().contains("sidecar"));
}

#[tokio::test]
async fn request_timeout_maps_to_timeout_error() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/quote"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(Duration::from_millis(400))
                .set_body_json(quote_body()),
        )
        .mount(&server)
        .await;
    let c = SidecarClient::with_timeout(server.uri(), TOKEN, Duration::from_millis(60)).unwrap();
    let err = c.quotes(&["VCB".into()]).await.unwrap_err();
    assert_eq!(err.code(), ErrorCode::Timeout);
    assert!(err.is_retryable());
}

fn fast_stack(server: &MockServer, ttl: CacheTtl) -> ResilientProvider<SidecarClient> {
    ResilientProvider::new(
        client(server),
        RateLimiter::new(Default::default()),
        RetryConfig {
            max_attempts: 3,
            base_delay: Duration::from_millis(5),
            max_delay: Duration::from_millis(20),
        },
        ttl,
    )
}

#[tokio::test]
async fn stack_retries_retryable_then_caches() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/quote"))
        .respond_with(ResponseTemplate::new(503).set_body_json(serde_json::json!({
            "error": {"code": "UPSTREAM_ERROR", "message": "tạm lỗi", "retryable": true}
        })))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/quote"))
        .respond_with(ResponseTemplate::new(200).set_body_json(quote_body()))
        .expect(1) // only once: the second call must be served from cache
        .mount(&server)
        .await;

    let p = fast_stack(&server, CacheTtl::default());
    let env = p.quotes(&["VCB".into()]).await.unwrap();
    assert_eq!(env.data[0].price, 93_200.0);
    assert!(!env.meta.stale);
    let again = p
        .quotes_with_priority(&["VCB".into()], Priority::High)
        .await
        .unwrap();
    assert_eq!(again.data[0].symbol, "VCB");
    server.verify().await;
}

#[tokio::test]
async fn stack_does_not_retry_or_cache_no_source_keys() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/quote"))
        .respond_with(ResponseTemplate::new(503).set_body_json(serde_json::json!({
            "error": {"code": "NO_SOURCE_KEYS", "message": "no keys", "retryable": false}
        })))
        .expect(2) // two calls, no retries, no negative caching
        .mount(&server)
        .await;
    let p = fast_stack(&server, CacheTtl::default());
    for _ in 0..2 {
        let err = p.quotes(&["VCB".into()]).await.unwrap_err();
        assert_eq!(err.code(), ErrorCode::NoSource);
    }
    server.verify().await;
}

#[tokio::test]
async fn stack_serves_stale_after_upstream_starts_failing() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/market/breadth"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "data": {"asOf": "2026-12-18T03:00:00Z", "advance": 200, "decline": 120, "unchanged": 40,
                     "ceiling": 5, "floor": 2, "total": 360},
            "meta": {"source": "fhsc", "fetchedAt": "2026-12-18T03:00:00Z", "stale": false, "demo": false}
        })))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/market/breadth"))
        .respond_with(ResponseTemplate::new(503).set_body_json(serde_json::json!({
            "error": {"code": "UPSTREAM_ERROR", "message": "down", "retryable": true}
        })))
        .mount(&server)
        .await;

    let ttl = CacheTtl {
        breadth: Duration::from_millis(10),
        ..Default::default()
    };
    let p = Arc::new(fast_stack(&server, ttl));
    let fresh = p.breadth().await.unwrap();
    assert!(!fresh.meta.stale);
    assert_eq!(fresh.data.advance, 200);
    tokio::time::sleep(Duration::from_millis(30)).await;
    let stale = p.breadth().await.unwrap();
    assert!(stale.meta.stale);
    assert_eq!(stale.data.total, 360);
}
