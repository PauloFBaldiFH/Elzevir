//! Caranguejo bibliotecário com lupa diante da estante, para as páginas de "não encontrado".
//! O desenho é um SVG só de curvas, traçado da imagem que Paulo escolheu em 2026-12-28.
//! Há uma cópia só dele, a que o servidor entrega, lida aqui na compilação.
use std::{fs, path::Path};

const SVG: &str =
    include_str!("../../../../../crates/elzevir-web/assets/elzevir-searching-crab.svg");

pub fn svg() -> String {
    SVG.to_owned()
}

pub fn salvar_svg(destino: impl AsRef<Path>) -> std::io::Result<()> {
    fs::write(destino, svg())
}
