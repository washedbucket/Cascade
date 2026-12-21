#!/usr/bin/env sh
set -eu
commit=4b1a27fa0eb875bbca4f6cfe936e3d65adc685c0
base="https://raw.githubusercontent.com/ggml-org/llama.cpp/$commit/models"
dest="${CASCADE_VOCAB_DIR:-$(dirname "$0")/../target/vocab}"
mkdir -p "$dest"
for name in aquila baichuan bert-bge command-r deepseek-coder deepseek-llm falcon gemma-4 gpt-2 gpt-neox llama-bpe llama-spm mpt nomic-bert-moe phi-3 qwen2 qwen35 refact starcoder; do
  for suffix in gguf gguf.inp gguf.out; do
    file="ggml-vocab-$name.$suffix"
    [ -s "$dest/$file" ] && continue
    curl -fsSL --proto '=https' "$base/$file" -o "$dest/$file.part" && mv "$dest/$file.part" "$dest/$file" || rm -f "$dest/$file.part"
  done
done
ls "$dest"
