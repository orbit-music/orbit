//! Shows the site on this computer, and nowhere else.

use std::{fs, path::Path};

use tiny_http::{Header, Request, Response, Server};

use crate::site::{self, Data};

const ADDRESS: &str = "localhost:4000";

pub fn serve(out: &Path, data: &Data) -> Result<(), Box<dyn std::error::Error>> {
    site::write(out, data)?;
    let server = Server::http(ADDRESS).map_err(|error| format!("{ADDRESS}: {error}"))?;
    println!("The site is at http://{ADDRESS}. Changed files show up when you reload the page.");
    for request in server.incoming_requests() {
        // Browsers close connections all the time, which is nothing to stop for.
        let _ = answer(request, out, data);
    }
    Ok(())
}

fn answer(request: Request, out: &Path, data: &Data) -> std::io::Result<()> {
    let url = request.url().to_owned();
    let path = url.split(['?', '#']).next().unwrap_or_default();
    let path = match path.trim_start_matches('/') {
        "" => "index.html",
        path => path,
    };
    if path.ends_with(".html")
        && let Err(error) = site::write(out, data)
    {
        eprintln!("{error}");
        return request.respond(Response::from_string(error.to_string()).with_status_code(500));
    }
    let content = match path.split('/').any(|part| part == "..") {
        false => fs::read(out.join(path)).ok(),
        true => None,
    };
    let Some(content) = content else {
        return request.respond(Response::from_string("Not found").with_status_code(404));
    };
    let headers = [("Content-Type", kind(path)), ("Cache-Control", "no-store")];
    let mut response = Response::from_data(content);
    for (name, value) in headers {
        response.add_header(Header::from_bytes(name, value).expect("both are plain text"));
    }
    request.respond(response)
}

fn kind(path: &str) -> &'static str {
    match path.rsplit_once('.').map(|(_, ending)| ending) {
        Some("html") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg") => "image/jpeg",
        _ => "application/octet-stream",
    }
}
