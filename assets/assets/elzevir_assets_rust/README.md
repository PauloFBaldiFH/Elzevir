# Elzevir — gerador de mascotes e ícones em Rust

Este pacote reúne **seis artes originais**, geradas por funções Rust:

- `src/assets/caranguejo_bibliotecario.rs` — caranguejo de óculos, paletó e livro; também versão recortada.
- `src/assets/caranguejo_bibliotecario_busca.rs` — caranguejo com lupa, expressão de dúvida e estante; usado nas páginas de "não encontrado". O SVG fica em `crates/elzevir-web/assets/elzevir-searching-crab.svg`, traçado em curvas a partir da imagem escolhida por Paulo, e o gerador o lê na compilação.
- `src/assets/caranguejo_leitor.rs` — caranguejo com óculos lendo um livro; versões com e sem fundo.
- `src/assets/elzevir_tray_icon.rs` — o novo ícone vetorial do caranguejo leitor, com óculos, livro e patas visíveis, a marca das telas. Mantém o nome e os formatos de saída anteriores.
- `src/assets/elzevir_app_icon.rs` — o ícone do programa, o selo laranja com o E vazado, para favicon, bandeja, atalho do Linux e janela do aplicativo.
- `src/assets/elzevir_backup_icon.rs` — caranguejo com um banco de dados, com cadeado para backups criptografados e sem cadeado para backups sem criptografia.

**Os desenhos são código vetorial, não PNG/JPG codificados em base64 ou arquivos de imagem externos.**

## Instalar e gerar

Requer Rust/Cargo e acesso às dependências na primeira compilação (`resvg`, `ico`).

```bash
cargo run --release
```

Saída: `generated-assets/`, com SVGs, PNGs (16, 24, 32, 48, 64, 128, 256, 512, 1024 px) e ICOs multi-resolução (16, 20, 24, 32, 40, 48, 64, 128, 256 px).

```bash
cargo run --release -- --only elzevir_app_icon
cargo run --release -- --only elzevir_tray_icon
cargo run --release -- --only caranguejo_bibliotecario_busca
cargo run --release -- --only elzevir_backup_icon
cargo run --release -- --only elzevir_backup_icon_unencrypted
cargo run --release -- --svg-only
cargo run --release -- --out ./assets-gerados
```

## Integrar ao repositório principal

Na raiz deste pacote, gere a marca com `cargo run --locked -- --only elzevir_tray_icon`.
Copie `generated-assets/elzevir_tray_icon.svg` para `crates/elzevir-web/assets/elzevir-mark.svg`
na raiz do repositório. As barras do catálogo e da equipe usam esse SVG.

Gere o ícone do programa com `cargo run --locked -- --only elzevir_app_icon`.
Copie `generated-assets/elzevir_app_icon.svg` para `crates/elzevir-web/assets/elzevir-icon.svg`
(favicon e atalho Linux). Os PNGs, o ICO e o ICNS de `desktop/icons/` vêm da mesma arte.
Copie `generated-assets/elzevir-tray.argb` para `crates/elzevir/src/tray/elzevir-tray.argb`.
A bandeja acrescenta o indicador de estado em tempo de execução.

## Licença

O código foi preparado para integração ao seu repositório. Verifique a compatibilidade de licenças das dependências antes de distribuir, conforme as políticas do seu projeto.
