//! The training core: tensors with gradients, the networks, the optimizer and the data they learn from. The harness
//! re-exports it as `train`, beside the jobs that need its tools.

pub(crate) use inference_engine::engine;

pub mod data;
pub use inference_gemm::{device, gemm};
pub mod grad;
pub mod moe;
pub mod net;
pub mod optim;
pub mod scan;
pub mod vocab;
