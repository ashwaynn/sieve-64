# Sieve 64

A localhost chess analysis web app **to help a learner comprehend the "Whys"** of the various chess lines that an engine suggests for a given chess position.

**The App is powered by Stockfish chess engine and an LLM running in tandem.** 

The app's core idea is for the chess engine to produce the top engine lines ***(deterministic output)*** for a given Chess position (represented by a FEN) which are then fed into an LLM. The LLM then **elaborates** on the deterministic engine lines in a human friendly language which would help a learner better comprehend the key aspects and intricacies of the chess lines *(especially the longer and more nuanced ones)*. 

> *The LLM **never computes** best moves for a given position to avoid the risk of hallucinations. It **just explains** what the Chess engine had already computed.*


Essentially, this setup **aims to help the learner "sieve" through the various chess lines** that could stem from a given position and learn about the "whys" and "why nots" of the lines with more clarity!

> *Side note: In Mathematics, prime numbers have a lot of sieving techniques associated with them. Then why not for engine lines in Chess? Let's sieve them all ;)*

## The Tech Stack *(v1.0.0)*

- **Frontend:** React, Vite, react-chessboard, chess.js.
- **Backend:** Rust (Axum, Tokio, reqwest *(rustls)*, serde/serde_json, shakmaty, anyhow)
- External: Stockfish (UCI over stdin/stdout), An LLM API of User's Choice (Claude/OpenAI/Google).

## Key Design Ideas *(v1.0.0)*

- **LLM never computes moves**: Deterministic engine output is the ground truth based on which the LLM generates the explanation prose.

- **Persistent engine process and serialized access**: Persistent engine process helps keep the startup cost as a one-time fee. The engine communicates via UCI *(Universal Chess Interface)*. This protocol is **inherently stateful** because the engine's response to a command relies on the sequence of preceding instructions it had received *(an internal, ordered state machine is maintained)*. Therefore the **UCI access is serialized** to avoid the corruption of the engine's state (one search at a time).<br> 
*NOTE: UCI is often misunderstood to be stateless based on the FEN ingestion aspect of the protocol where FEN is a self contained snapshot of a chess position from a game given as input to the engine. But the engine still maintains other state across commands such as `setoption`, `position`, `ucinewgame`, etc. which is what out-of-order commands could corrupt.*

- **LLMs sit behind a Trait**: Allows the code to be LLM vendor/provider agnostic. The LLM to be used is swappable via config.

- **Utilizes `rustls` and not native-tls**: Ensures that the TLS protocol handling is carried out by memory safe Rust and only a small, audited set of crypto primitives is implemented via C (`aws-lc-rs`), essentially reducing the memory unsafe attack surface.

- **Threat model's scope is set to that of a locally hosted app**: Hence no mechanisms such as user account authentication, authorization and user activity audit logging have been introduced in the app. I will soon be posting a blog covering the details of the opted threat model for the project.

## Setup

### Core Tech Stack

The project was developed and tested using 
- `Rust` 1.96 
- `Node` 24.19 
- `Stockfish` 18 AVX2 (as the engine) 
- `claude-opus-5`, `gpt-6-astra` and `gemini-3.1-pro-preview` (as the LLM providers & models). 

The project also needs `cmake` and a C toolchain (build dependency for `aws-lc-rs`).

### Guidelines for `.env`

Set the following environment variables in the `.env` file of the Rust backend:
- `SIEVE64_ENGINE_PATH` with the path to the Stockfish binary

- At least 1 of the following providers' keys - `ANTHROPIC_API_KEY`/ `OPENAI_API_KEY`/`GOOGLE_API_KEY`.

- Comma-separated `*_MODELS` list for every Provider whose key has been set in the previous step. E.g. 
    ```
    ANTHROPIC_MODELS=claude-opus-5
    OPENAI_MODELS=gpt-6-astra
    GOOGLE_MODELS=gemini-3.1-pro-preview
    ```
- If no provider key is set or no models have been set for a configured provider key, the backend would fail to start.

- One could also optionally set `SIEVE64_DEFAULT_MODEL` to a provider:model (claude/openai/google) combination of their choice.

- The environment variables are not autoloaded. So one should utilize `set -a; source backend/.env; set +a` before running the backend. **NOTE:** Make sure to quote the values of any `*_MODELS` variables that have spaces (`OPENAI_MODELS="a, b"`). Otherwise, bash would leave the variable unset *(and worse, would run the text following the first space as a command)*.

## Run

- For backend: `cargo run`
- For Frontend: `npm run dev` *(also run `npm install` once in `frontend/` before npm's run command)*

*Suggestion:* Set a spending cap in the console of the LLM provider of your choice before first use to prevent any overspending.

## Supply-chain Risks

- Like most of the software projects out there, this project also utilizes third-party dependencies that could probably have vulnerabilities in them or worse, could have been turned into a medium to deliver malicious code and constitute a supply-chain attack.

- So following general OSS hygiene is highly recommended, such as running `cargo audit`/`npm audit` from time to time to learn about any relevant security advisories, employing a cooldown period (a few days or so) before applying non-security patches/routine feature upgrades, etc. I will be covering more on this topic in my upcoming blog.

## License
Sieve 64 is licensed under the [GNU General Public License v3.0](LICENSE).
