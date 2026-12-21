//! Tests of GGUF parsing: metadata, tensors and the model shape, defaults, expert metadata, custom alignment and
//! malformed files.

use cascade_cli::engine::gguf::{DEFAULT_ALIGNMENT, GgmlType, Gguf, Value};

#[derive(Default)]
struct Builder {
    metadata: Vec<u8>,
    metadata_count: u64,
    tensors: Vec<u8>,
    tensor_count: u64,
    data: Vec<u8>,
    version: u32,
    magic: u32,
    alignment: u64,
}

fn string_bytes(value: &str) -> Vec<u8> {
    let mut out = (value.len() as u64).to_le_bytes().to_vec();
    out.extend_from_slice(value.as_bytes());
    out
}

impl Builder {
    fn new() -> Self {
        Self { version: 3, magic: 0x4655_4747, alignment: DEFAULT_ALIGNMENT, ..Self::default() }
    }

    fn with_alignment(mut self, alignment: u64) -> Self {
        self.alignment = alignment;
        self
    }

    fn kv(mut self, key: &str, type_id: u32, payload: &[u8]) -> Self {
        self.metadata.extend_from_slice(&string_bytes(key));
        self.metadata.extend_from_slice(&type_id.to_le_bytes());
        self.metadata.extend_from_slice(payload);
        self.metadata_count += 1;
        self
    }

    fn string_kv(self, key: &str, value: &str) -> Self {
        let payload = string_bytes(value);
        self.kv(key, 8, &payload)
    }

    fn u32_kv(self, key: &str, value: u32) -> Self {
        self.kv(key, 4, &value.to_le_bytes())
    }

    fn u64_kv(self, key: &str, value: u64) -> Self {
        self.kv(key, 10, &value.to_le_bytes())
    }

    fn f32_kv(self, key: &str, value: f32) -> Self {
        self.kv(key, 6, &value.to_bits().to_le_bytes())
    }

    fn bool_kv(self, key: &str, value: bool) -> Self {
        self.kv(key, 7, &[value as u8])
    }

    fn string_array_kv(mut self, key: &str, values: &[&str]) -> Self {
        let mut payload = 8u32.to_le_bytes().to_vec();
        payload.extend_from_slice(&(values.len() as u64).to_le_bytes());
        for value in values {
            payload.extend_from_slice(&string_bytes(value));
        }
        self = self.kv(key, 9, &payload);
        self
    }

    fn tensor(mut self, name: &str, dimensions: &[u64], kind: GgmlType, bytes: u64) -> Self {
        let offset = self.data.len() as u64;
        self.tensors.extend_from_slice(&string_bytes(name));
        self.tensors.extend_from_slice(&(dimensions.len() as u32).to_le_bytes());
        for dimension in dimensions {
            self.tensors.extend_from_slice(&dimension.to_le_bytes());
        }
        let type_id = match kind {
            GgmlType::F32 => 0u32,
            GgmlType::F16 => 1,
            GgmlType::Q4_0 => 2,
            GgmlType::Q8_0 => 8,
            GgmlType::Q4K => 12,
            GgmlType::Q6K => 14,
            _ => 0,
        };
        self.tensors.extend_from_slice(&type_id.to_le_bytes());
        self.tensors.extend_from_slice(&offset.to_le_bytes());
        self.tensor_count += 1;
        self.data.resize(self.data.len() + bytes as usize, 0);
        let padding = (self.alignment - (self.data.len() as u64 % self.alignment)) % self.alignment;
        self.data.resize(self.data.len() + padding as usize, 0);
        self
    }

    fn raw_tensor(mut self, name: &str, dimensions: &[u64], type_id: u32, offset: u64) -> Self {
        self.tensors.extend_from_slice(&string_bytes(name));
        self.tensors.extend_from_slice(&(dimensions.len() as u32).to_le_bytes());
        for dimension in dimensions {
            self.tensors.extend_from_slice(&dimension.to_le_bytes());
        }
        self.tensors.extend_from_slice(&type_id.to_le_bytes());
        self.tensors.extend_from_slice(&offset.to_le_bytes());
        self.tensor_count += 1;
        self
    }

    fn build(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&self.magic.to_le_bytes());
        out.extend_from_slice(&self.version.to_le_bytes());
        out.extend_from_slice(&self.tensor_count.to_le_bytes());
        out.extend_from_slice(&self.metadata_count.to_le_bytes());
        out.extend_from_slice(&self.metadata);
        out.extend_from_slice(&self.tensors);
        let padding = (self.alignment - (out.len() as u64 % self.alignment)) % self.alignment;
        out.resize(out.len() + padding as usize, 0);
        out.extend_from_slice(&self.data);
        out
    }
}

fn llama_model() -> Builder {
    llama_model_with(Builder::new())
}

fn llama_model_with(builder: Builder) -> Builder {
    builder
        .string_kv("general.architecture", "llama")
        .string_kv("general.name", "Test Llama")
        .u64_kv("llama.context_length", 8192)
        .u64_kv("llama.embedding_length", 512)
        .u64_kv("llama.block_count", 4)
        .u32_kv("llama.attention.head_count", 8)
        .u32_kv("llama.attention.head_count_kv", 2)
        .f32_kv("llama.attention.layer_norm_rms_epsilon", 1e-5)
        .f32_kv("llama.rope.freq_base", 10000.0)
        .bool_kv("tokenizer.ggml.add_bos_token", true)
        .string_array_kv("tokenizer.ggml.tokens", &["<s>", "hello", "world"])
        .tensor("token_embd.weight", &[512, 32], GgmlType::Q4_0, 512 * 32 / 32 * 18)
        .tensor("blk.0.attn_norm.weight", &[512], GgmlType::F32, 512 * 4)
        .tensor("output.weight", &[512, 3], GgmlType::Q6K, 512 * 3 / 256 * 210)
}

#[test]
fn parses_metadata_tensors_and_derived_model_shape() {
    let bytes = llama_model().build();
    let model = Gguf::parse(&bytes).unwrap();
    assert_eq!(model.version, 3);
    assert_eq!(model.alignment, 32);
    assert_eq!(model.architecture(), Some("llama"));
    assert_eq!(model.name(), Some("Test Llama"));
    assert_eq!(model.context_length(), Some(8192));
    assert_eq!(model.block_count(), Some(4));
    assert_eq!(model.head_count(), Some(8));
    assert_eq!(model.head_count_kv(), Some(2));
    assert_eq!(model.key_length(), Some(64));
    assert_eq!(model.vocab_size(), Some(3));
    assert_eq!(model.rope_freq_base(), Some(10000.0));
    assert_eq!(model.rms_norm_epsilon(), Some(1e-5));
    assert_eq!(model.get("tokenizer.ggml.add_bos_token").and_then(Value::as_bool), Some(true));
    assert_eq!(model.tensors.len(), 3);
    assert_eq!(model.parameters(), 512 * 32 + 512 + 512 * 3);
    assert_eq!(model.tensor("blk.0.attn_norm.weight").unwrap().bytes, 2048);
    assert_eq!(model.quantization(), Some("Q4_0"));
    assert_eq!(model.kv_bytes_per_token(), Some(4 * 2 * (64 + 64) * 2));
    assert_eq!(model.data_offset % model.alignment, 0);
}

#[test]
fn head_count_kv_defaults_to_head_count_and_missing_keys_stay_none() {
    let bytes = Builder::new()
        .string_kv("general.architecture", "qwen3")
        .u32_kv("qwen3.attention.head_count", 16)
        .u64_kv("qwen3.embedding_length", 2048)
        .build();
    let model = Gguf::parse(&bytes).unwrap();
    assert_eq!(model.head_count_kv(), Some(16));
    assert_eq!(model.key_length(), Some(128));
    assert_eq!(model.context_length(), None);
    assert_eq!(model.kv_bytes_per_token(), None);
    assert_eq!(model.expert_count(), None);
    assert_eq!(model.parameters(), 0);
}

#[test]
fn expert_metadata_is_read_for_moe_models() {
    let bytes = Builder::new()
        .string_kv("general.architecture", "qwen3moe")
        .u32_kv("qwen3moe.expert_count", 128)
        .u32_kv("qwen3moe.expert_used_count", 8)
        .build();
    let model = Gguf::parse(&bytes).unwrap();
    assert_eq!(model.expert_count(), Some(128));
    assert_eq!(model.expert_used_count(), Some(8));
}

#[test]
fn custom_alignment_is_honored() {
    let bytes = llama_model_with(Builder::new().with_alignment(64).u32_kv("general.alignment", 64)).build();
    let model = Gguf::parse(&bytes).unwrap();
    assert_eq!(model.alignment, 64);
    assert_eq!(model.data_offset % 64, 0);
}

#[test]
fn malformed_files_are_rejected_without_panicking() {
    let valid = llama_model().build();

    let mut bad_magic = valid.clone();
    bad_magic[0] = 0;
    assert!(Gguf::parse(&bad_magic).is_err());

    let mut bad_version = valid.clone();
    bad_version[4..8].copy_from_slice(&99u32.to_le_bytes());
    assert!(Gguf::parse(&bad_version).is_err());

    let data_offset = Gguf::parse(&valid).unwrap().data_offset as usize;
    for cut in [0, 4, 12, 24, 40, valid.len() / 2, data_offset, data_offset + 4] {
        assert!(Gguf::parse(&valid[..cut]).is_err(), "truncation at {cut} must fail");
    }

    let mut huge_tensor_count = valid.clone();
    huge_tensor_count[8..16].copy_from_slice(&u64::MAX.to_le_bytes());
    assert!(Gguf::parse(&huge_tensor_count).is_err());

    let mut huge_metadata_count = valid.clone();
    huge_metadata_count[16..24].copy_from_slice(&u64::MAX.to_le_bytes());
    assert!(Gguf::parse(&huge_metadata_count).is_err());

    let unsupported_type = Builder::new().raw_tensor("t", &[32], 24, 0).build();
    assert!(Gguf::parse(&unsupported_type).is_err());

    let overflow_dimensions = Builder::new().raw_tensor("t", &[u64::MAX, u64::MAX], 0, 0).build();
    assert!(Gguf::parse(&overflow_dimensions).is_err());

    let misaligned = Builder::new().raw_tensor("t", &[32], 0, 7).build();
    assert!(Gguf::parse(&misaligned).is_err());

    let past_end = Builder::new().raw_tensor("t", &[1024], 0, 0).build();
    assert!(Gguf::parse(&past_end).is_err());

    let zero_dimension = Builder::new().raw_tensor("t", &[0], 0, 0).build();
    assert!(Gguf::parse(&zero_dimension).is_err());

    let block_mismatch = Builder::new().raw_tensor("t", &[17], 2, 0).build();
    assert!(Gguf::parse(&block_mismatch).is_err());

    let bad_alignment = Builder::new().u32_kv("general.alignment", 7).build();
    assert!(Gguf::parse(&bad_alignment).is_err());

    let mut non_utf8 = Builder::new().string_kv("general.architecture", "llama").build();
    let position = non_utf8.windows(5).position(|w| w == b"llama").unwrap();
    non_utf8[position] = 0xff;
    assert!(Gguf::parse(&non_utf8).is_err());

    let nested_array =
        Builder::new().kv("x", 9, &[9u32.to_le_bytes().as_slice(), 1u64.to_le_bytes().as_slice()].concat()).build();
    assert!(Gguf::parse(&nested_array).is_err());

    let giant_array =
        Builder::new().kv("x", 9, &[0u32.to_le_bytes().as_slice(), u64::MAX.to_le_bytes().as_slice()].concat()).build();
    assert!(Gguf::parse(&giant_array).is_err());

    let giant_string = Builder::new().kv("x", 8, &u64::MAX.to_le_bytes()).build();
    assert!(Gguf::parse(&giant_string).is_err());
}

#[test]
fn ggml_type_sizes_match_the_block_layout() {
    assert_eq!(GgmlType::Q4_0.bytes_for(32).unwrap(), 18);
    assert_eq!(GgmlType::Q8_0.bytes_for(64).unwrap(), 68);
    assert_eq!(GgmlType::Q4K.bytes_for(256).unwrap(), 144);
    assert_eq!(GgmlType::Q6K.bytes_for(512).unwrap(), 420);
    assert_eq!(GgmlType::F32.bytes_for(10).unwrap(), 40);
    assert_eq!(GgmlType::Bf16.bytes_for(10).unwrap(), 20);
    assert!(GgmlType::Q4_0.bytes_for(31).is_err());
    // 4 was Q4_2, removed from ggml long ago (39 is now MXFP4).
    assert!(GgmlType::from_id(4).is_err());
}

#[test]
fn inspect_reports_real_gguf_metadata_instead_of_defaults() {
    let dir = extras::tmp::tempdir().unwrap();
    let path = dir.path().join("test-model.gguf");
    std::fs::write(&path, llama_model().build()).unwrap();
    let manifest = cascade_cli::engine::inspect_sync(&path).unwrap();
    assert_eq!(manifest.format, "gguf");
    assert_eq!(manifest.context, 8192);
    assert_eq!(manifest.architecture.as_deref(), Some("llama"));
    assert_eq!(manifest.quantization.as_deref(), Some("Q4_0"));
    assert_eq!(manifest.tensors, 3);
    assert_eq!(manifest.kv_bytes_per_token, Some(2048));
    let info = cascade_cli::model::inspect(&path).unwrap();
    assert_eq!(info.id, "test-model");
    assert_eq!(info.context, 8192);
}

#[test]
fn duplicate_metadata_keys_and_tensor_names_are_rejected() {
    let duplicate_key =
        Builder::new().string_kv("general.architecture", "llama").string_kv("general.architecture", "qwen2").build();
    assert!(Gguf::parse(&duplicate_key).is_err());
    let duplicate_tensor = Builder::new()
        .tensor("output.weight", &[32], GgmlType::F32, 32 * 4)
        .tensor("output.weight", &[32], GgmlType::F32, 32 * 4)
        .build();
    assert!(Gguf::parse(&duplicate_tensor).is_err());
}

#[test]
fn small_files_cannot_demand_huge_metadata_allocations() {
    let elements = 24u64 << 20;
    let mut payload = 0u32.to_le_bytes().to_vec();
    payload.extend_from_slice(&elements.to_le_bytes());
    payload.resize(payload.len() + elements as usize, 0);
    let amplified = Builder::new().kv("tokenizer.ggml.scores", 9, &payload).build();
    let error = Gguf::parse(&amplified).unwrap_err();
    assert!(format!("{error:#}").contains("memory"), "{error:#}");
}

#[test]
fn mutated_and_truncated_files_never_panic() {
    let valid = llama_model().build();
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    for round in 0..4000 {
        let mut bytes = valid.clone();
        let flips = 1 + (next() % 8) as usize;
        for _ in 0..flips {
            let position = (next() as usize) % bytes.len();
            bytes[position] = next() as u8;
        }
        if round % 3 == 0 {
            let cut = (next() as usize) % bytes.len();
            bytes.truncate(cut);
        }
        if let Ok(parsed) = Gguf::parse(&bytes) {
            let _ = parsed.parameters();
            let _ = parsed.tensor_bytes();
            let _ = parsed.quantization();
            let _ = parsed.kv_bytes_per_token();
            let _ = parsed.vocab_size();
        }
    }
}
