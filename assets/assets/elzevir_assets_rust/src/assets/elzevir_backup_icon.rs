//! Ícones vetoriais do Elzevir para backups, com e sem cadeado.

pub fn svg() -> String {
    format!("{SVG_BODY}{SVG_LOCK}</svg>")
}

pub fn svg_unencrypted() -> String {
    format!("{SVG_BODY}</svg>")
}

const SVG_BODY: &str = r###"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128" width="128" height="128">

  <g fill="#9E2208">
    <path d="M23 64 C21 75, 25 84, 33 93 C35 84, 34 74, 31 66 Z" />
    <path d="M105 64 C107 75, 103 84, 95 93 C93 84, 94 74, 97 66 Z" />
  </g>


  <path fill="#E43717" d="M16 64 L10 57 L19 52 L15 43 L25 40 L24 30 L34 30 L37 21 L46 24 L52 16 L59 22
       L64 15 L69 22 L76 16 L82 24 L91 21 L94 30 L104 30 L103 40 L113 43 L109 52 L118 57 L112 64
       C105 74, 86 79, 64 79 C42 79, 23 74, 16 64 Z" />


  <path fill="#9E2208" d="M27 71 C41 77, 87 77, 101 71 C89 79, 39 79, 27 71 Z" />


  <g fill="#E43717">
    <path d="M17 61 C9 66, 9 80, 26 97 C24 85, 22 77, 25 68 Z" />
    <path d="M111 61 C119 66, 119 80, 102 97 C104 85, 106 77, 103 68 Z" />
  </g>


  <ellipse cx="52" cy="52" rx="6.5" ry="9" fill="#0B0B0C" />
  <ellipse cx="50.5" cy="48.5" rx="2.8" ry="3.8" fill="#FFFFFF" />
  <ellipse cx="76" cy="52" rx="6.5" ry="9" fill="#0B0B0C" />
  <ellipse cx="74.5" cy="48.5" rx="2.8" ry="3.8" fill="#FFFFFF" />


  <g fill="#25635B">
    <ellipse cx="64" cy="70" rx="21" ry="5.5" fill="#327F75" />
    <path d="M43 70 L43 76 C43 79.5, 85 79.5, 85 76 L85 70 C85 73.5, 43 73.5, 43 70 Z" />
    <path d="M43 79.5 L43 87 C43 90.5, 85 90.5, 85 87 L85 79.5 C85 83, 43 83, 43 79.5 Z" />
    <path d="M43 90.5 L43 98 C43 101.5, 85 101.5, 85 98 L85 90.5 C85 94, 43 94, 43 90.5 Z" />
  </g>


  <g fill="#E43717">
    <path d="M31 66 C27 75, 31 85, 43 88 C47 89, 51 87, 53 84 L44 82 L51 78 C47 75, 40 75, 37 68 Z" />
    <path d="M97 66 C101 75, 97 85, 85 88 C81 89, 77 87, 75 84 L84 82 L77 78 C81 75, 88 75, 91 68 Z" />
  </g>
"###;

const SVG_LOCK: &str = r###"

  <path fill="none" stroke="#F59E0B" stroke-width="3.2" stroke-linecap="round" d="M58.5 83 V78.5 C58.5 74.5, 69.5 74.5, 69.5 78.5 V83" />
  <rect x="55" y="83" width="18" height="15" rx="3" fill="#F59E0B" />
  <circle cx="64" cy="89.5" r="1.8" fill="#18181B" />
  <rect x="63" y="90" width="2" height="4" rx="1" fill="#18181B" />
"###;
