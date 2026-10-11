//! The runtime fan-out over the concrete LLM backends.
//!
//! [`Provider`] is one enum with a variant per real provider; its
//! [`LlmProvider`] impl simply forwards `analyze` to whichever variant is held.
//! This is how a caller selects a backend *at runtime* (the user picks one per
//! request) without a trait object.
//!
//! Why an enum and not `Box<dyn LlmProvider>`: the trait returns `impl Future`
//! (native `async fn` in a trait), which is not object-safe, so no `dyn` form
//! exists — and a trait object would mean a heap allocation and a vtable hop on
//! every call. The set of providers here is *closed and known* (exactly three),
//! which is precisely the shape an enum models: dispatch stays static and
//! allocation-free, and adding a provider is a compiler-checked new variant
//! rather than an open-ended registration.

use super::claude::ClaudeProvider;
use super::google::GoogleProvider;
use super::openai::OpenAiProvider;
use super::{AnalysisRequest, LlmExplanation, LlmProvider};

/// One of the available LLM backends, chosen at runtime. Each variant owns a
/// fully-constructed provider (its HTTP client, API key, and model string).
pub enum Provider {
    Claude(ClaudeProvider),
    OpenAi(OpenAiProvider),
    Google(GoogleProvider),
}

impl LlmProvider for Provider {
    /// Forward to the held provider. Written as an `async fn` that `.await`s each
    /// arm rather than a `match` that returns the futures: each provider's future
    /// is a distinct compiler-generated type, so the arms can't share a return
    /// type directly. Awaiting each one collapses them to the common
    /// `Output = anyhow::Result<LlmExplanation>`, which is what this method yields.
    async fn analyze(&self, request: AnalysisRequest) -> anyhow::Result<LlmExplanation> {
        match self {
            Provider::Claude(provider) => provider.analyze(request).await,
            Provider::OpenAi(provider) => provider.analyze(request).await,
            Provider::Google(provider) => provider.analyze(request).await,
        }
    }
}
