// SPDX-License-Identifier: GPL-3.0-or-later
// Runs in every page. Styles go through the style object because the pages of
// Elzevir refuse inline styles.
function (values) {
  if (window.top !== window || window.location.href.startsWith(values.home)) return;
  const draw = () => {
    const button = document.createElement("button");
    button.type = "button";
    button.id = "elzevir-mobile-back";
    button.textContent = navigator.language.toLowerCase().startsWith("pt") ? values.pt : values.en;
    Object.assign(button.style, {
      position: "fixed",
      left: "12px",
      bottom: "12px",
      zIndex: "2147483647",
      minHeight: "48px",
      padding: "0 16px",
      border: "2px solid #0f172a",
      borderRadius: "24px",
      background: "#f97316",
      color: "#0f172a",
      font: "600 16px system-ui, sans-serif",
    });
    button.addEventListener("click", () => window.location.assign(values.home));
    document.body.append(button);
  };
  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", draw, { once: true });
  } else {
    draw();
  }
}
