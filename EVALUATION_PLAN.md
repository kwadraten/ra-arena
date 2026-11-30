# Vera20kArena 评测计划

- **环境**：RunPod `linux-x64` 容器，预编译二进制 + `0711` Linux ELF 版 `iron` 陪练。
- **赛制**：`plot`（无矿柱）与 `YiKuaiDiOre.yrm`（有矿柱）**7 人混战**，50% 两两混合 Elo + 50% Bradley–Terry 模型。
- **归档**：不限 Token 与时间；全程记录 Agent 行动轨迹、**整个开发进程的 Token 使用量**（含输入、输出、缓存与子代理消耗）以及**模型开发总耗时**，最终与 Bot 目录源码一并提交至 GitHub。若中途因欠费中断，**续跑时只发“继续”**，最终耗时记录**原时间与续跑时间的总和**。

---

## 1. 主力模型单兵开发评测（最高优先级）

- **规则**：各自使用官方 Harness；**禁止使用子代理**；开发**单国家 AI**（`bot.json` 声明所选单国）。
- **待测模型**：
  - [ ] Claude Opus 5.5 (claude code)
  - [ ] GPT-6.2 Sol (codex)
  - [ ] Gemini 4 Neon (antigravity-cli)
  - [ ] DeepSeek-V4.1-Flash (dsh)
  - [ ] Qwen4-Max (qoder)
  - [ ] GLM-5.4 (zcode)
  - [ ] Kimi K3.1 Pro (kimi code)
  - [ ] SWE-2.1 (devin)
  - [ ] Grok 4.3 Beta (grok build)
  - [ ] Mimo V2.6 Pro (mimo code)
  - [ ] Minimax-M3.1-Flash (Minimax Code)
  - [ ] Doubao-Seed-2.1 Pro (opencode)
  - [ ] Mistral Large 4 (mistral vibe)
  - [ ] Muse Wonder Full (muse code)

---

## 2. 主力模型协调子代理评测

- **规则**：统一使用 `opencode`；提示词**强制使用多子代理**（子代理固定为 `DeepSeek-V4.1-Flash`）；开发**泛用全国家 AI**（`bot.json` 声明 `0..9`）。
- **待测父代理模型**：
  - [ ] Claude Opus 5.5
  - [ ] Claude Fable 5.2
  - [ ] GPT-6.2 Sol
  - [ ] GPT-6.2 Astra
  - [ ] Gemini 4 Carbon
  - [ ] Gemini 4 Neon
  - [ ] DeepSeek-V4-Pro
  - [ ] Qwen4-Max
  - [ ] GLM-5.4
  - [ ] Kimi K3.1 Pro
  - [ ] Grok 4.3 Beta
  - [ ] Doubao-Seed-2.1 Pro
  - [ ] Mistral Large 4

---

## 3. 子代理（Flash 级别）能力评测

- **规则**：统一使用 `opencode`；父代理固定为**第 2 项最强模型**；提示词**强制使用多子代理**；开发**泛用全国家 AI**（`bot.json` 声明 `0..9`）。
- **待测子代理模型**：
  - [ ] DeepSeek-V4.1-Flash
  - [ ] Gemini 4 Hydrogen
  - [ ] Gemini 3.8 Flash
  - [ ] GPT-6 Luna
  - [ ] Claude Haiku 5.5
  - [ ] GLM-5.3-Flash
  - [ ] Qwen 4 Flash
  - [ ] Doubao-Seed-2.1 Turbo
  - [ ] Doubao-Seed-2.1 Lite
  - [ ] MiniMax M3.1-Flash
  - [ ] Kimi K3.1 Pro-Highspeed
  - [ ] Mistral Small 4
  - [ ] Ministral 3
