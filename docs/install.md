# Install

## Static binary

Each [release](https://github.com/smolkov/sprcode/releases) has static
binaries for Linux and binaries for macOS, both for x86_64 and aarch64. For
example, on Linux x86_64:

```sh
version=1.2.1
name=sprcode-$version-x86_64-unknown-linux-musl   # macOS: aarch64-apple-darwin
url=https://github.com/smolkov/sprcode/releases/download/v$version
curl -fLO "$url/$name.tar.gz" -O "$url/SHA256SUMS"
sha256sum -c --ignore-missing SHA256SUMS          # macOS: shasum -a 256 -c --ignore-missing
tar xf "$name.tar.gz"
install -d ~/.local/bin && install "$name/sprcode" ~/.local/bin/
```

## Debian and Ubuntu

On Debian and Ubuntu, download the `.deb` of the release (`amd64` or
`arm64`); it brings the shell completions:

```sh
curl -fLO https://github.com/smolkov/sprcode/releases/download/v1.2.1/sprcode_1.2.1-1_amd64.deb
sudo apt install ./sprcode_1.2.1-1_amd64.deb
```

## From source

From crates.io, built from source (needs Rust and a C compiler):

```sh
cargo install sprcode --locked
```

## Verify a download

The checksums show that a download is complete; that the pipeline of this
repository built it shows its provenance, with a current `gh`:

```sh
gh attestation verify sprcode_1.2.1-1_amd64.deb --repo smolkov/sprcode
```

## Shell completion

```sh
echo 'source <(sprcode completion bash)' >> ~/.bashrc   # bash
echo 'source <(sprcode completion zsh)'  >> ~/.zshrc    # zsh
echo 'sprcode completion fish | source'  >> ~/.config/fish/config.fish
```

Tab then completes commands, options, and the configured models for
`--model`. `elvish` and `powershell` work too; see
[`spec/command.md`](../spec/command.md), "sprcode completion".

Next: [configure a provider](configuration.md). To build from a checkout, see
[Development](development.md).
