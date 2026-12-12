use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use axum::{Router, extract::Request};
use tower::ServiceBuilder;

/// Only the count survives a request. Never attach paths, headers or peer addresses.
#[derive(Default)]
pub struct Traffic {
    total: Arc<AtomicU64>,
    reported: u64,
}

impl Traffic {
    pub fn track(&self, router: Router) -> Router {
        let total = self.total.clone();
        router.layer(ServiceBuilder::new().map_request(move |request: Request| {
            if request.uri().path() != "/ready" {
                total.fetch_add(1, Ordering::Relaxed);
            }
            request
        }))
    }

    pub fn summary(&mut self) -> Option<String> {
        let total = self.total.load(Ordering::Relaxed);
        let requests = total - self.reported;
        self.reported = total;
        (requests != 0).then(|| format!("requests={requests} total={total}"))
    }
}
