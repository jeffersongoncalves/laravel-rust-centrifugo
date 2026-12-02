use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use laravel::Application;
use laravel::config::Env;
use laravel::http::client;
use laravel_rust_centrifugo::{Centrifugo, CentrifugoConfig, CentrifugoError, sign_hs256, user_id};
use serde_json::{Value, json};

fn centrifugo() -> Centrifugo {
    Centrifugo::new(CentrifugoConfig {
        api_key: "key".into(),
        token_secret: "secret".into(),
        ..CentrifugoConfig::default()
    })
}

#[test]
fn signs_known_jwt() {
    // {"sub":"1"} signed with "secret" (cross-checked with Python's hmac/hashlib).
    assert_eq!(
        sign_hs256(&json!({ "sub": "1" }), "secret"),
        "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxIn0.8qZF8vbN3UpcanXFc-mPXJkOPN01-bRch8XX3rToP1U"
    );
    assert_eq!(user_id(r"App\Models\User", 7), "App.Models.User.7");
}

#[test]
fn tokens_carry_claims() {
    let token = centrifugo()
        .subscription_token("u1", "private-orders")
        .unwrap();
    let claims: Value = serde_json::from_slice(
        &URL_SAFE_NO_PAD
            .decode(token.split('.').nth(1).unwrap())
            .unwrap(),
    )
    .unwrap();
    assert_eq!(claims["sub"], "u1");
    assert_eq!(claims["channel"], "private-orders");
    assert!(claims["exp"].as_i64().unwrap() > 1_700_000_000);
    assert!(matches!(
        Centrifugo::default().connection_token("u1"),
        Err(CentrifugoError::Config(_))
    ));
}

#[tokio::test]
async fn broadcasts_through_the_api() {
    Application::configure()
        .replace_env(Env::default())
        .create()
        .scope(async || {
            let http = client::fake()
                .with("*/broadcast", json!({ "result": {} }))
                .with("*/publish", json!({ "error": { "code": 102, "message": "unknown channel" } }));
            let c = centrifugo();

            c.broadcast(&["orders", "private-u1"], "OrderShipped", json!({ "id": 7, "socket": "x" }))
                .await
                .unwrap();
            c.broadcast(&[], "Nothing", json!({})).await.unwrap();
            assert!(matches!(
                c.api("publish", json!({ "channel": "x", "data": {} })).await,
                Err(CentrifugoError::Api { .. })
            ));

            let sent = http.sent();
            assert_eq!(sent.len(), 2);
            assert_eq!(sent[0].url(), "http://127.0.0.1:8000/api/broadcast");
            assert_eq!(sent[0].header("x-api-key"), Some("key"));
            let body: Value = sent[0].json().unwrap();
            assert_eq!(
                body,
                json!({ "channels": ["orders", "private-u1"], "data": { "event": "OrderShipped", "data": { "id": 7 } } })
            );
        })
        .await;
}
