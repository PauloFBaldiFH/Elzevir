// SPDX-License-Identifier: GPL-3.0-or-later
//! What the staff see after an operation at the desk: once done, it answers `303` to its
//! page, which says what happened (docs/specs/catalog/barcode-scan.md, item 31). A browser
//! opens that page at once, and so do the tests that read the answer.

/// Whether `path` takes an operation of the desk or of the patron's record.
fn operates(path: &str) -> bool {
    let Some(operation) = path.strip_prefix("/equipe/") else {
        return false;
    };
    let of_record = operation
        .strip_prefix("leitores/")
        .and_then(|rest| rest.split_once('/'))
        .map(|(_, action)| action.split('?').next().unwrap_or_default());
    matches!(
        operation,
        "busca" | "circulacao/devolucao" | "circulacao/devolucao/reserva" | "circulacao/renovacao"
    ) || matches!(
        of_record,
        Some(
            "circulacao"
                | "desfazer"
                | "emprestimos"
                | "conta"
                | "reservas"
                | "mensagens"
                | "restricoes"
                | "matricula"
                | "carteirinha"
                | "mesclar"
        )
    )
}

/// The page shown after `response` to a form sent to `path`: the one it sends the browser
/// to, read with `open`, when the operation was done, or else `response` itself.
pub(crate) fn shown(path: &str, response: String, open: impl FnOnce(&str) -> String) -> String {
    let head = response.split("\r\n\r\n").next().unwrap_or_default();
    let location = head
        .strip_prefix("HTTP/1.0 303 ")
        .filter(|_| operates(path))
        .and_then(|_| {
            head.lines()
                .find_map(|line| line.strip_prefix("location: "))
        })
        // A code to read there, or another patron's card, did no operation yet.
        .filter(|to| !to.contains("codigo=") && !to.contains("atendimento="))
        // The header's form also searches: only its readings lead to a desk.
        .filter(|to| path != "/equipe/busca" || to.starts_with("/equipe/circulacao/"))
        .map(str::to_owned);
    match location {
        Some(page) => open(&page),
        None => response,
    }
}
