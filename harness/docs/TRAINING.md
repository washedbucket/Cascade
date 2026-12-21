# Training and exporting models

Cascade trains on the computer it runs on. Everything below works on GGUF models and on Hugging Face folders (safetensors or PyTorch files with `config.json` and `tokenizer.json`).

## Build a model from nothing

`cascade train agent` trains Cascade Mini, the built-in agent model (see `CASCADE_MINI.md`). `cascade train create job.json` trains any blueprint; leave `tokenizer` empty and a byte-level BPE vocabulary is learned from the data.

### Language model shapes

`cascade train preset <name> --data d.jsonl --output m.gguf` starts from one of these blueprints (`cascade train
bases` lists them; the desktop app's Train ▸ New model page shows them as cards). The engine serves every one of them,
MTP drafting included.

| Preset | Shape |
| --- | --- |
| `dense` | Grouped-query attention and SwiGLU in every layer (Llama, Qwen) |
| `moe` | Mixture of experts: 8 experts, 2 per token, in every layer (Mixtral, Qwen MoE) |
| `mla` | Multi-head latent attention: keys and values pass through a small shared latent, which is all the cache keeps (DeepSeek V2) |
| `mla-moe` | Latent attention, experts and a multi-token prediction head (DeepSeek V3) |
| `hybrid` | Short convolutions and sliding-window attention with full attention every fourth layer (LFM2, Gemma 3) |
| `mtp` | Dense with a multi-token prediction head: the head learns the token after next and the engine drafts with it |

A blueprint in a job file can mix them: `mla_rank` and `mla_rope` turn on latent attention, `mtp` and `mtp_weight`
the prediction head, `experts` and per-layer `moe` the experts, per-layer `mixer` attention, sliding or conv.

### Other bases

`cascade train base <kind> --data <file or folder> --output m.gguf` trains a model that is not a text-only language
model, and `cascade train run m.gguf "prompt" [--image p.png] [--audio s.wav] [--output out.png]` runs it. They train
from nothing on this computer and save one GGUF file (`general.architecture = cascade-<kind>`).

| Kind | What it does | Data |
| --- | --- | --- |
| `classifier` | Text or a row of numbers in, a label out: decisions, intents, spam, sentiment | JSONL: `{"text": ..., "label": ...}` or `{"features": {...}, "label": ...}` |
| `vision` | A picture and a question in, an answer out | JSONL: `{"image": "a.png", "prompt": ..., "text": answer}` |
| `audio` | Speech or sound and a question in, an answer out | JSONL: `{"audio": "a.wav", "prompt": ..., "text": answer}` |
| `omni` | Pictures and sound in one model | JSONL with `image` and `audio` |
| `image` | Picture generation (flow-matching transformer over patches) | A folder of pictures (file names are prompts) or JSONL `{"image", "text"}` |
| `video` | Short video generation (patches of every frame attend to each other) | A folder of videos or JSONL `{"video", "text"}` |
| `shape` | 3D shape generation (occupancy grid, meshed after sampling) | A folder of .glb, .obj or .stl files or JSONL `{"model", "text"}` |

A JSON file passed with `--spec` changes the shape (`width`, `layers`, `heads`, `image_size`, `patch`, `frames`,
`voxels`, `audio_seconds` and the rest of `train::bases::Spec`). The code is in `harness/src/train/bases/`.

### License of the models you train

Models trained from nothing with these bases and shapes (Cascade Mini included) are yours to use as you wish, commercially
too: their files carry `general.license = Apache-2.0`, and the authors of Cascade claim nothing in them
(`harness/NOTICE.md`). Adapters and fine-tunes of other people's models keep those models' licenses.

## Fine-tune a ready model

| Command | What it trains | Memory |
| --- | --- | --- |
| `cascade train lora <model> --data d.jsonl --output a.lora.gguf` | a low-rank adapter on the attention projections | small: the adapter and its optimizer state |
| `cascade train finetune <model> --data d.jsonl --output m.gguf` | every projection at full precision (post-training) | about 16 bytes per trained weight; `--target attn_q --target ffn_down` limits it |
| `cascade train merge <model> a.lora.gguf --output m.gguf` | folds an adapter into the model | |

`finetune` refuses to start when the trained weights would not fit the memory Cascade may use, and suggests fewer targets or LoRA. It writes a complete model with the trained matrices stored as `--store f16` (default), `f32` or `q8_0`, and every other tensor copied unchanged. Training data is JSONL with `messages` (chat turns; only assistant turns are learned), `prompt` and `completion`, or `text`, or a plain text file.

## Export

`cascade train export <model> <output> --format <format>`:

| Format | Result |
| --- | --- |
| `gguf-f16`, `gguf-q8_0`, `gguf-q4_0` | one GGUF file; F16 also expands quantized tensors, Q8_0 and Q4_0 quantize float matrices |
| `hf-f16`, `hf-bf16`, `hf-f32` | a Hugging Face folder: `model.safetensors`, `config.json`, `tokenizer.json`, `tokenizer_config.json` |

The Hugging Face export writes Llama, Qwen2 and Qwen3 models with byte-level BPE vocabularies (GPT-2, Llama 3, Qwen and Cascade's own learned vocabulary), with query and key rows returned to the split-halves rotary layout. Checked with `transformers` 5.18: exported Cascade Mini, Llama and Qwen3 folders load directly and their logits match Cascade's to 0.0013, 0.0001 and 0.0001. SentencePiece vocabularies, mixture-of-experts models and Llama 3 rotary scaling factors are refused with a message rather than written wrong.

## Distillation

A stronger model (the teacher) teaches a small local model (the student). The teacher is any model Cascade can talk to: one behind an API key (`provider:openai:gpt-4.1`, OpenRouter, Anthropic, a custom endpoint) or a local GGUF model (`local:<id>`).

```
cascade train distill --teacher provider:openai:gpt-4.1 --student models/qwen2.5-0.5b.gguf \
  --output out/qwen-distilled.gguf --topics "Rust, SQL, explaining code" --count 500
```

1. Prompts come from `--prompts` (one per line, or JSONL with `prompt` or `messages`); when there are fewer than `--count`, the teacher writes more about `--topics` (self-instruct), without repeats.
2. The teacher answers every prompt (four at a time for API teachers); the pairs are saved as `<output>.distill.jsonl`, which can be reused, edited or trained on again.
3. When the teacher is local and has the same tokenizer as the student, its top 20 next-token probabilities are attached to every answer position, and the student learns the teacher's distribution: the loss is `alpha · T² · KL(teacher ‖ student at temperature T) + (1 − alpha) · cross entropy` (`distill_temperature`, default 2, and `distill_alpha`, default 0.5, in the schedule). `--text-only` turns this off; API teachers always train on text.
4. The student is trained with LoRA (`--method lora`, default; `--rank`) or full fine-tuning (`--method full`).

In the desktop app, `/distill` opens the same job with progress updates.
