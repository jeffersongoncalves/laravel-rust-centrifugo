![Laravel Rust Centrifugo](banners/laravel-rust-centrifugo.png)

# Laravel Rust Centrifugo

[![Release](https://img.shields.io/github/v/release/jeffersongoncalves/laravel-rust-centrifugo?style=flat-square)](https://github.com/jeffersongoncalves/laravel-rust-centrifugo/releases)
[![Tests](https://img.shields.io/github/actions/workflow/status/jeffersongoncalves/laravel-rust-centrifugo/tests.yml?branch=main&label=tests&style=flat-square)](https://github.com/jeffersongoncalves/laravel-rust-centrifugo/actions/workflows/tests.yml)
[![License](https://img.shields.io/github/license/jeffersongoncalves/laravel-rust-centrifugo?style=flat-square)](LICENSE.md)

[Centrifugo](https://centrifugal.dev) client for [Laravel for Rust](https://laravel.com/rust). It broadcasts events through the server HTTP API and signs the HS256 connection and subscription JWTs your browser client needs. Built on the framework's HTTP client — `laravel::http::client::fake()` works in your tests.

Rust port of [jeffersongoncalves/laravel-centrifugo](https://github.com/jeffersongoncalves/laravel-centrifugo). Laravel for Rust's broadcasting only ships Reverb and Log connections, so this is a standalone service rather than a broadcast driver.

> Laravel for Rust is in beta (0.x). This crate follows it and may break with it until 1.0.

## Installation

```toml
[dependencies]
laravel-rust-centrifugo = { git = "https://github.com/jeffersongoncalves/laravel-rust-centrifugo" }
```

```rust
Application::configure()
    .with_providers(|providers| {
        providers.add(laravel_rust_centrifugo::CentrifugoServiceProvider);
    })
```

## Configuration

| Env | Default | Meaning |
|---|---|---|
| `CENTRIFUGO_API_URL` | `http://127.0.0.1:8000/api` | Server HTTP API |
| `CENTRIFUGO_API_KEY` | — | Sent as `X-API-Key` |
| `CENTRIFUGO_TOKEN_HMAC_SECRET` | — | Same value as Centrifugo's `client.token.hmac_secret_key` |
| `CENTRIFUGO_TOKEN_TTL` | `3600` | Token lifetime in seconds |

## Usage

```rust
use laravel::container::Inject;
use laravel_rust_centrifugo::{Centrifugo, CentrifugoError, user_id};
use serde_json::json;

async fn example(centrifugo: Inject<Centrifugo>) -> Result<(), CentrifugoError> {
    // Laravel-style payload: { event, data } on every channel
    centrifugo
        .broadcast(&["orders", "private-user.1"], "OrderShipped", json!({ "id": 7 }))
        .await?;

    // tokens for the browser (centrifuge-js `token` / `getToken`)
    let user = user_id(r"App\Models\User", 1); // "App.Models.User.1", same as the PHP package
    let connection = centrifugo.connection_token(&user)?;
    let subscription = centrifugo.subscription_token(&user, "private-user.1")?;

    // any other server API method
    centrifugo.api("presence", json!({ "channel": "orders" })).await?;
    Ok(())
}
```

Serve the tokens from your own authenticated routes, after checking that the user may join the channel. `broadcast` drops a `socket` key from the payload, as Laravel does.

Errors:

- `Config`: no token secret is set.
- `Api { status, body }`: a non-2xx answer, or an `error` in the body.
- `Http`: the request itself failed.

## Testing

```bash
cargo test
```

## License

The MIT License (MIT). See [LICENSE](LICENSE.md).
