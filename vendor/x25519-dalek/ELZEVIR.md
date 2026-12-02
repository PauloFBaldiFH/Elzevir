# Compatibilidade com os backups age

O Elzevir usa a API 2 de `x25519-dalek` por meio de `age 0.11.5`.
O manifesto publicado restringe o backend a `curve25519-dalek 4`. Esta cópia
permite usar a versão corrigida 5.1.0. A implementação X25519 em
`src/x25519.rs` e os vetores de teste são os publicados pelo projeto dalek.
[RUSTSEC-2026-0620](https://rustsec.org/advisories/RUSTSEC-2026-0620.html)

A origem é o pacote `x25519-dalek 2.0.1` do crates.io, SHA-256
`c7e468321c81fb07fa7f4c636c3972b9100f0346e5b6a9f2bd0603a52f7ed277`,
sob a licença BSD de três cláusulas incluída em `LICENSE`. No manifesto
normalizado, a dependência do backend passa de 4 para 5.1 e o Rust mínimo
acompanha o backend. Em `src/lib.rs`, foi removido o atributo da feature
inexistente `bench`. O benchmark usa Criterion.

Remover o patch de `Cargo.toml` e esta cópia quando a cadeia publicada de
`age` aceitar o backend corrigido e passar na auditoria. Verificar a leitura
de um backup anterior com sua chave original ao atualizar.
