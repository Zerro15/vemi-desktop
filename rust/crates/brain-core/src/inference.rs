//! Готовые реализации портов вывода (используются и вне тестов).

use async_trait::async_trait;

use crate::error::Result;
use crate::ports::{Inference, InferenceRequest, InferenceResponse};

/// Заглушка инференса: ничего не «думает».
///
/// Нужна, когда каскад работает только на правилах (или модель ещё не подключена).
pub struct NoopInference;

#[async_trait]
impl Inference for NoopInference {
    async fn complete(&self, _req: InferenceRequest) -> Result<InferenceResponse> {
        Ok(InferenceResponse {
            text: String::new(),
        })
    }
}
