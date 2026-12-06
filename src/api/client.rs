use std::time::Duration;

use futures::Stream;
use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE};
use serde::{de::DeserializeOwned, Serialize};
use tokio_stream::StreamExt;

use crate::config::Config;

#[allow(dead_code)]
pub struct Client {
    inner: reqwest::Client,
    base_url: String,
    token: Option<String>,
}

#[allow(dead_code)]
impl Client {
    pub fn new(config: &Config) -> crate::error::Result<Self> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| crate::error::Error::Network(e.to_string()))?;

        Ok(Self {
            inner: client,
            base_url: config.api_url.trim_end_matches('/').to_string(),
            token: config.token.clone(),
        })
    }

    pub fn set_token(&mut self, token: String) {
        self.token = Some(token);
    }

    pub fn clear_token(&mut self) {
        self.token = None;
    }

    pub fn token(&self) -> Option<&str> {
        self.token.as_deref()
    }

    pub async fn get<T: DeserializeOwned>(&self, path: &str) -> crate::error::Result<T> {
        let url = format!("{}{}", self.base_url, path);
        let mut req = self.inner.get(&url);

        if let Some(token) = &self.token {
            req = req.header(AUTHORIZATION, format!("Bearer {}", token));
        }

        let resp = req.send().await?;
        Self::handle_response(resp).await
    }

    /// GET that tolerates an empty body (returns Null), for endpoints that
    /// return nothing when there is no data (e.g. logs of a skipped build).
    pub async fn get_lenient(&self, path: &str) -> crate::error::Result<serde_json::Value> {
        let url = format!("{}{}", self.base_url, path);
        let mut req = self.inner.get(&url);
        if let Some(token) = &self.token {
            req = req.header(AUTHORIZATION, format!("Bearer {}", token));
        }
        let resp = req.send().await?;
        let status = resp.status().as_u16();
        if status == 401 {
            return Err(crate::error::Error::Auth("unauthorized — token may have expired".into()));
        }
        if !resp.status().is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(crate::error::Error::Api {
                status,
                message: body,
            });
        }
        let text = resp.text().await?;
        if text.trim().is_empty() {
            return Ok(serde_json::Value::Null);
        }
        serde_json::from_str(&text)
            .map_err(|e| crate::error::Error::Parse(format!("failed to parse response: {} — body: {}", e, text)))
    }

    pub async fn post<T: DeserializeOwned, B: Serialize>(
        &self,
        path: &str,
        body: &B,
    ) -> crate::error::Result<T> {
        let url = format!("{}{}", self.base_url, path);
        let mut req = self
            .inner
            .post(&url)
            .header(CONTENT_TYPE, "application/json");

        if let Some(token) = &self.token {
            req = req.header(AUTHORIZATION, format!("Bearer {}", token));
        }

        let resp = req.json(body).send().await?;
        Self::handle_response(resp).await
    }

    pub async fn post_empty<B: Serialize>(
        &self,
        path: &str,
        body: &B,
    ) -> crate::error::Result<()> {
        let url = format!("{}{}", self.base_url, path);
        let mut req = self
            .inner
            .post(&url)
            .header(CONTENT_TYPE, "application/json");

        if let Some(token) = &self.token {
            req = req.header(AUTHORIZATION, format!("Bearer {}", token));
        }

        let resp = req.json(body).send().await?;
        Self::handle_empty_response(resp).await
    }

    pub async fn put<T: DeserializeOwned, B: Serialize>(
        &self,
        path: &str,
        body: &B,
    ) -> crate::error::Result<T> {
        let url = format!("{}{}", self.base_url, path);
        let mut req = self
            .inner
            .put(&url)
            .header(CONTENT_TYPE, "application/json");

        if let Some(token) = &self.token {
            req = req.header(AUTHORIZATION, format!("Bearer {}", token));
        }

        let resp = req.json(body).send().await?;
        Self::handle_response(resp).await
    }

    pub async fn delete<T: DeserializeOwned>(&self, path: &str) -> crate::error::Result<T> {
        let url = format!("{}{}", self.base_url, path);
        let mut req = self.inner.delete(&url);

        if let Some(token) = &self.token {
            req = req.header(AUTHORIZATION, format!("Bearer {}", token));
        }

        let resp = req.send().await?;
        Self::handle_response(resp).await
    }

    pub async fn delete_empty(&self, path: &str) -> crate::error::Result<()> {
        let url = format!("{}{}", self.base_url, path);
        let mut req = self.inner.delete(&url);

        if let Some(token) = &self.token {
            req = req.header(AUTHORIZATION, format!("Bearer {}", token));
        }

        let resp = req.send().await?;
        Self::handle_empty_response(resp).await
    }

    pub async fn delete_json<T: DeserializeOwned, B: Serialize>(
        &self,
        path: &str,
        body: &B,
    ) -> crate::error::Result<T> {
        let url = format!("{}{}", self.base_url, path);
        let mut req = self
            .inner
            .delete(&url)
            .header(CONTENT_TYPE, "application/json");

        if let Some(token) = &self.token {
            req = req.header(AUTHORIZATION, format!("Bearer {}", token));
        }

        let resp = req.json(body).send().await?;
        Self::handle_response(resp).await
    }

    pub async fn sse_stream(
        &self,
        path: &str,
    ) -> crate::error::Result<impl Stream<Item = crate::error::Result<String>>> {
        let url = format!("{}{}", self.base_url, path);
        // SSE streams are long-lived: use a client without the default 30s
        // timeout so watch mode isn't killed mid-stream.
        let sse_client = reqwest::Client::builder()
            .build()
            .map_err(|e| crate::error::Error::Network(e.to_string()))?;
        let mut req = sse_client.get(&url).header(ACCEPT, "text/event-stream");

        if let Some(token) = &self.token {
            req = req.header(AUTHORIZATION, format!("Bearer {}", token));
        }

        let resp = req.send().await?;

        if !resp.status().is_success() {
            let status = resp.status().as_u16();
            let body = resp.text().await.unwrap_or_default();
            return Err(crate::error::Error::Api {
                status,
                message: body,
            });
        }

        let stream = resp
            .bytes_stream()
            .map(|chunk| {
                match chunk {
                    Ok(bytes) => {
                        let text = String::from_utf8_lossy(&bytes).to_string();
                        Ok(text)
                    }
                    Err(e) => Err(crate::error::Error::Streaming(e.to_string())),
                }
            });

        Ok(stream)
    }

    pub(super) async fn handle_response<T: DeserializeOwned>(
        resp: reqwest::Response,
    ) -> crate::error::Result<T> {
        let status = resp.status().as_u16();
        if status == 401 {
            return Err(crate::error::Error::Auth("unauthorized — token may have expired".into()));
        }

        if !resp.status().is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(crate::error::Error::Api {
                status,
                message: body,
            });
        }

        let text = resp.text().await?;
        serde_json::from_str(&text).map_err(|e| {
            crate::error::Error::Parse(format!("failed to parse response: {} — body: {}", e, text))
        })
    }

    pub(super) async fn handle_empty_response(resp: reqwest::Response) -> crate::error::Result<()> {
        let status = resp.status().as_u16();
        if status == 401 {
            return Err(crate::error::Error::Auth("unauthorized — token may have expired".into()));
        }

        if !resp.status().is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(crate::error::Error::Api {
                status,
                message: body,
            });
        }

        Ok(())
    }
}
