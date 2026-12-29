//! Lets GPUI download the images it shows by address, which it leaves to the app.

use std::pin::Pin;

use gpui_kit::{
    Result,
    http_client::{AsyncBody, HttpClient, Request, Response, Url, http::HeaderValue},
};

use crate::{local, spotify};

pub struct ImageClient;

type Answer = Pin<Box<dyn Future<Output = Result<Response<AsyncBody>>> + Send>>;

impl HttpClient for ImageClient {
    fn user_agent(&self) -> Option<&HeaderValue> {
        None
    }

    fn proxy(&self) -> Option<&Url> {
        None
    }

    fn send(&self, request: Request<AsyncBody>) -> Answer {
        let url = request.uri().to_string();
        Box::pin(async move {
            let bytes = match local::image(&url) {
                Some(bytes) => bytes?,
                None => spotify::fetch_image(url).await?,
            };
            Ok(Response::new(bytes.into()))
        })
    }
}
