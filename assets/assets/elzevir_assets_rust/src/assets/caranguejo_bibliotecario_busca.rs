//! Ilustração original vetorial construída com formas SVG em Rust.
//! Não lê ou incorpora a imagem JPEG de referência.
use std::{fs, path::Path};

pub fn svg() -> String {
    r###"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1536 1147" width="1536" height="1147">
<defs>
<linearGradient id="shell" x1="0" y1="0" x2=".96" y2="1"><stop stop-color="#fe5900"/><stop offset=".55" stop-color="#f74a00"/><stop offset="1" stop-color="#e94400"/></linearGradient>
<linearGradient id="lens" x1="0" y1="0" x2="1" y2="1"><stop stop-color="#ffbe95"/><stop offset="1" stop-color="#ff926d"/></linearGradient>
<linearGradient id="glass" x1="0" y1="0" x2="1" y2="1"><stop stop-color="#e4f8fb"/><stop offset="1" stop-color="#b4d6df"/></linearGradient>
</defs>
<g stroke="#1b1c29" stroke-width="10" stroke-linecap="round" stroke-linejoin="round">
<!-- Estante e livros, todos na mesma perspectiva e apoiados nas prateleiras -->
<path d="M978 134 L1343 79 L1343 345 L978 347Z" fill="#6b3a29"/>
<path d="M1101 146 L1469 97 L1469 346 L1101 348Z" fill="#78432e"/>
<path d="M978 134 L1101 146 L1101 348 L978 347Z" fill="#a9693f"/>
<path d="M978 134 L1343 79 L1469 97 L1101 146Z" fill="#8a5033"/>
<path d="M978 368 L1343 371 L1343 636 L978 580Z" fill="#6b3a29"/>
<path d="M1101 367 L1469 370 L1469 617 L1101 568Z" fill="#78432e"/>
<path d="M978 368 L1101 367 L1101 568 L978 580Z" fill="#a9693f"/>
<path d="M978 580 L1343 636 L1469 617 L1101 568Z" fill="#c5854f"/>
<path d="M978 601 L1343 662 L1343 927 L978 814Z" fill="#6b3a29"/>
<path d="M1101 587 L1469 641 L1469 889 L1101 789Z" fill="#78432e"/>
<path d="M978 601 L1101 587 L1101 789 L978 814Z" fill="#a9693f"/>
<path d="M978 814 L1343 927 L1469 889 L1101 789Z" fill="#c5854f"/>
<path d="M1033 347 L1033 165 L1089 169 L1089 347Z" fill="#9c6c3a"/>
<path d="M997 347 L1033 347 L1033 165 L997 169Z" fill="#c69054"/>
<path d="M997 326 L1033 325 L1033 316 L997 317Z" fill="#fff0ce" stroke="none"/>
<path d="M997 205 L1033 201 L1033 192 L997 196Z" fill="#fff0ce" stroke="none"/>
<path d="M997 347 L1033 347 L1033 165 L997 169Z" fill="none"/>
<path d="M1064 347 L1064 161 L1121 166 L1121 347Z" fill="#2c7a4f"/>
<path d="M1033 347 L1064 347 L1064 161 L1033 165Z" fill="#3fa26b"/>
<path d="M1033 325 L1064 324 L1064 315 L1033 316Z" fill="#ffd05d" stroke="none"/>
<path d="M1033 201 L1064 198 L1064 189 L1033 192Z" fill="#ffd05d" stroke="none"/>
<path d="M1033 347 L1064 347 L1064 161 L1033 165Z" fill="none"/>
<path d="M1126 332 L1097 166 L1154 171 L1183 332Z" fill="#3b7f8c"/>
<path d="M1092 347 L1126 332 L1097 166 L1064 184Z" fill="#55a9b8"/>
<path d="M1088 327 L1123 312 L1121 303 L1087 319Z" fill="#fff0ce" stroke="none"/>
<path d="M1069 216 L1103 198 L1102 190 L1068 208Z" fill="#fff0ce" stroke="none"/>
<path d="M1092 347 L1126 332 L1097 166 L1064 184Z" fill="none"/>
<path d="M1255 346 L1255 141 L1313 147 L1313 346Z" fill="#5a1027"/>
<path d="M1209 346 L1255 346 L1255 141 L1209 146Z" fill="#7d1936"/>
<path d="M1209 322 L1255 321 L1255 311 L1209 312Z" fill="#ffd05d" stroke="none"/>
<path d="M1209 186 L1255 182 L1255 171 L1209 176Z" fill="#ffd05d" stroke="none"/>
<path d="M1209 346 L1255 346 L1255 141 L1209 146Z" fill="none"/>
<path d="M1296 346 L1296 136 L1354 142 L1354 346Z" fill="#c99a30"/>
<path d="M1255 346 L1296 346 L1296 136 L1255 141Z" fill="#ffd05d"/>
<path d="M1255 321 L1296 320 L1296 310 L1255 311Z" fill="#7d1936" stroke="none"/>
<path d="M1255 182 L1296 178 L1296 167 L1255 171Z" fill="#7d1936" stroke="none"/>
<path d="M1255 346 L1296 346 L1296 136 L1255 141Z" fill="none"/>
<path d="M1351 345 L1351 129 L1409 136 L1409 346Z" fill="#215a60"/>
<path d="M1296 346 L1351 345 L1351 129 L1296 136Z" fill="#2f7880"/>
<path d="M1296 320 L1351 319 L1351 308 L1296 310Z" fill="#fff0ce" stroke="none"/>
<path d="M1296 178 L1351 172 L1351 161 L1296 167Z" fill="#fff0ce" stroke="none"/>
<path d="M1296 346 L1351 345 L1351 129 L1296 136Z" fill="none"/>
<path d="M1037 586 L1037 414 L1093 413 L1093 580Z" fill="#215a60"/>
<path d="M997 413 L1037 414 L1093 413 L1053 411Z" fill="#fff0ce"/>
<path d="M997 580 L1037 586 L1037 414 L997 413Z" fill="#2f7880"/>
<path d="M997 560 L1037 565 L1037 556 L997 551Z" fill="#ffd05d" stroke="none"/>
<path d="M997 446 L1037 448 L1037 440 L997 438Z" fill="#ffd05d" stroke="none"/>
<path d="M997 580 L1037 586 L1037 414 L997 413Z" fill="none"/>
<path d="M1068 590 L1068 415 L1125 414 L1125 584Z" fill="#cc5c3d"/>
<path d="M1037 414 L1068 415 L1125 414 L1093 413Z" fill="#fff0ce"/>
<path d="M1037 586 L1068 590 L1068 415 L1037 414Z" fill="#ff8461"/>
<path d="M1037 565 L1068 569 L1068 561 L1037 556Z" fill="#fff0ce" stroke="none"/>
<path d="M1037 448 L1068 450 L1068 442 L1037 440Z" fill="#fff0ce" stroke="none"/>
<path d="M1037 586 L1068 590 L1068 415 L1037 414Z" fill="none"/>
<path d="M1108 596 L1108 435 L1165 433 L1165 590Z" fill="#a47741"/>
<path d="M1068 433 L1108 435 L1165 433 L1125 431Z" fill="#fff0ce"/>
<path d="M1068 590 L1108 596 L1108 435 L1068 433Z" fill="#d2a169"/>
<path d="M1068 571 L1108 577 L1108 569 L1068 564Z" fill="#7d1936" stroke="none"/>
<path d="M1068 465 L1108 468 L1108 460 L1068 457Z" fill="#7d1936" stroke="none"/>
<path d="M1068 590 L1108 596 L1108 435 L1068 433Z" fill="none"/>
<path d="M1251 618 L1251 422 L1309 420 L1309 610Z" fill="#38703a"/>
<path d="M1203 420 L1251 422 L1309 420 L1261 419Z" fill="#fff0ce"/>
<path d="M1203 611 L1251 618 L1251 422 L1203 420Z" fill="#4d934f"/>
<path d="M1203 588 L1251 594 L1251 585 L1203 578Z" fill="#fff0ce" stroke="none"/>
<path d="M1203 459 L1251 461 L1251 452 L1203 449Z" fill="#fff0ce" stroke="none"/>
<path d="M1203 611 L1251 618 L1251 422 L1203 420Z" fill="none"/>
<path d="M1292 624 L1292 424 L1350 422 L1350 616Z" fill="#5a1027"/>
<path d="M1251 422 L1292 424 L1350 422 L1309 420Z" fill="#fff0ce"/>
<path d="M1251 618 L1292 624 L1292 424 L1251 422Z" fill="#7d1936"/>
<path d="M1251 594 L1292 600 L1292 590 L1251 585Z" fill="#ffd05d" stroke="none"/>
<path d="M1251 461 L1292 464 L1292 454 L1251 452Z" fill="#ffd05d" stroke="none"/>
<path d="M1251 618 L1292 624 L1292 424 L1251 422Z" fill="none"/>
<path d="M1350 633 L1350 448 L1408 445 L1408 624Z" fill="#b68222"/>
<path d="M1292 445 L1350 448 L1408 445 L1350 442Z" fill="#fff0ce"/>
<path d="M1292 624 L1350 633 L1350 448 L1292 445Z" fill="#e7ad39"/>
<path d="M1292 602 L1350 611 L1350 601 L1292 593Z" fill="#7d1936" stroke="none"/>
<path d="M1292 481 L1350 485 L1350 475 L1292 472Z" fill="#7d1936" stroke="none"/>
<path d="M1292 624 L1350 633 L1350 448 L1292 445Z" fill="none"/>
<path d="M1030 822 L1030 656 L1086 648 L1086 810Z" fill="#c99a30"/>
<path d="M997 650 L1030 656 L1086 648 L1053 642Z" fill="#fff0ce"/>
<path d="M997 812 L1030 822 L1030 656 L997 650Z" fill="#ffd35a"/>
<path d="M997 793 L1030 802 L1030 794 L997 785Z" fill="#2f7880" stroke="none"/>
<path d="M997 682 L1030 689 L1030 681 L997 674Z" fill="#2f7880" stroke="none"/>
<path d="M997 812 L1030 822 L1030 656 L997 650Z" fill="none"/>
<path d="M1064 833 L1064 663 L1121 655 L1121 820Z" fill="#1f7a43"/>
<path d="M1030 656 L1064 663 L1121 655 L1086 648Z" fill="#fff0ce"/>
<path d="M1030 822 L1064 833 L1064 663 L1030 656Z" fill="#2da45d"/>
<path d="M1030 802 L1064 812 L1064 804 L1030 794Z" fill="#fff0ce" stroke="none"/>
<path d="M1030 689 L1064 697 L1064 688 L1030 681Z" fill="#fff0ce" stroke="none"/>
<path d="M1030 822 L1064 833 L1064 663 L1030 656Z" fill="none"/>
<path d="M1106 845 L1106 671 L1163 663 L1163 832Z" fill="#3f8199"/>
<path d="M1064 663 L1106 671 L1163 663 L1121 655Z" fill="#fff0ce"/>
<path d="M1064 833 L1106 845 L1106 671 L1064 663Z" fill="#5baac4"/>
<path d="M1064 812 L1106 825 L1106 816 L1064 804Z" fill="#fff0ce" stroke="none"/>
<path d="M1064 697 L1106 706 L1106 697 L1064 688Z" fill="#fff0ce" stroke="none"/>
<path d="M1064 833 L1106 845 L1106 671 L1064 663Z" fill="none"/>
<path d="M1171 850 L1142 678 L1200 669 L1229 836Z" fill="#c97239"/>
<path d="M1106 685 L1142 678 L1200 669 L1163 676Z" fill="#fff0ce"/>
<path d="M1134 854 L1171 850 L1142 678 L1106 685Z" fill="#fca062"/>
<path d="M1130 833 L1168 829 L1166 820 L1129 825Z" fill="#7d1936" stroke="none"/>
<path d="M1111 719 L1148 712 L1147 703 L1110 710Z" fill="#7d1936" stroke="none"/>
<path d="M1134 854 L1171 850 L1142 678 L1106 685Z" fill="none"/>
<path d="M1345 919 L1345 713 L1403 702 L1403 901Z" fill="#275f65"/>
<path d="M1276 699 L1345 713 L1403 702 L1334 689Z" fill="#fff0ce"/>
<path d="M1276 898 L1345 919 L1345 713 L1276 699Z" fill="#39838b"/>
<path d="M1276 874 L1345 894 L1345 884 L1276 864Z" fill="#ffd05d" stroke="none"/>
<path d="M1276 739 L1345 754 L1345 744 L1276 729Z" fill="#ffd05d" stroke="none"/>
<path d="M1276 898 L1345 919 L1345 713 L1276 699Z" fill="none"/>
<path d="M963 109 L1368 41 L1368 970 L963 836ZM978 134 L978 347 L1343 345 L1343 79ZM978 368 L978 580 L1343 636 L1343 371ZM978 601 L978 814 L1343 927 L1343 662Z" fill="#b47a48" fill-rule="evenodd"/>
<path d="M1368 41 L1503 64 L1503 925 L1368 970Z" fill="#91502f"/>
<!-- Três pares de patas: o lado direito espelha o esquerdo -->
<g fill="#f74a00">
<path d="M180 789 L89 861 Q73 889 88 946 L121 1012 Q136 1032 140 1002 L138 888 L223 831Z"/>
<path d="M89 861 L138 888" fill="none"/>
<path d="M236 823 L193 903 Q192 940 242 1019 Q262 1040 266 1010 L247 916 L301 853Z"/>
<path d="M193 903 L247 916" fill="none"/>
<path d="M336 850 Q318 905 336 962 Q354 1026 378 1026 Q396 1022 391 996 L396 860Z"/>
</g>
<g fill="#f74a00" transform="matrix(-1 0 0 1 922 0)">
<path d="M180 789 L89 861 Q73 889 88 946 L121 1012 Q136 1032 140 1002 L138 888 L223 831Z"/>
<path d="M89 861 L138 888" fill="none"/>
<path d="M236 823 L193 903 Q192 940 242 1019 Q262 1040 266 1010 L247 916 L301 853Z"/>
<path d="M193 903 L247 916" fill="none"/>
<path d="M336 850 Q318 905 336 962 Q354 1026 378 1026 Q396 1022 391 996 L396 860Z"/>
</g>
<!-- Cabeça: a mesma carapaça do caranguejo bibliotecário -->
<g transform="translate(-145 99) scale(.97)">
<path d="M316 538 Q314 525 307 516 Q296 498 310 487 Q320 480 342 477 Q347 471 338 452 Q327 431 335 424 Q341 420 363 422 Q382 424 378 406 Q370 381 376 372 Q381 366 401 374 Q423 384 426 366 L427 344 Q427 322 443 328 Q470 344 476 334 Q481 325 487 306 Q494 287 503 297 L520 311 Q531 319 537 303 L548 283 Q558 266 568 283 L586 298 Q598 305 607 287 Q622 260 633 277 L650 298 Q659 305 670 290 Q688 268 699 280 Q705 286 710 302 Q716 316 730 310 L743 299 Q762 288 766 306 L771 325 Q775 340 790 335 L803 328 Q823 321 824 343 L823 360 Q823 378 841 372 L858 369 Q878 365 873 386 L869 403 Q868 419 886 420 L902 421 Q918 420 914 438 L907 460 Q900 477 916 479 L935 485 Q952 491 941 508 L929 536 L895 590 Q766 650 627 650 Q467 650 350 590 Z" fill="url(#shell)" stroke-width="10.3"/>
<path d="M330 538 C357 413 473 320 594 320 C756 304 876 412 920 536" fill="none" stroke="#ff9018" stroke-width="12"/>
</g>
<!-- Rosto virado para a estante: a lente de lá é mais estreita -->
<g transform="translate(16 0)">
<path d="M340 522 Q254 512 192 540" fill="none"/>
<path d="M662 522 L690 516" fill="none"/>
<path d="M474 512 Q506 494 538 512" fill="none"/>
<circle cx="408" cy="524" r="68" fill="url(#lens)"/>
<ellipse cx="600" cy="524" rx="62" ry="68" fill="url(#lens)"/>
<path d="M366 512 L406 476 M562 512 L598 476" fill="none" stroke="#ffe3d2" stroke-width="16"/>
<ellipse cx="438" cy="526" rx="25" ry="36" fill="#1b1c29" stroke="none"/>
<ellipse cx="628" cy="526" rx="23" ry="36" fill="#1b1c29" stroke="none"/>
<ellipse cx="447" cy="511" rx="9" ry="11" fill="#fff" stroke="none"/>
<ellipse cx="636" cy="511" rx="8" ry="11" fill="#fff" stroke="none"/>
<path d="M486 622 Q514 600 540 620" fill="none"/>
</g>
<!-- Tronco do paletó -->
<path d="M176 612 C130 660 130 800 190 858 Q320 926 461 930 Q602 926 732 858 C792 800 792 660 746 612 Q640 690 461 692 Q282 690 176 612Z" fill="#79594b"/>
<!-- Colete, camisa e gravata -->
<path d="M376 688 Q461 696 584 686 L546 923 Q490 927 434 924Z" fill="#a39a46"/>
<path d="M384 689 Q480 697 578 687 L486 812Z" fill="#fff0ce"/>
<path d="M466 742 L508 742 L518 812 L488 846 L460 812Z" fill="#7d1936"/>
<path d="M462 696 L514 695 L508 742 L466 742Z" fill="#7d1936"/>
<circle cx="489" cy="884" r="7" fill="#1b1c29" stroke="none"/>
<!-- Lapelas, espelhadas -->
<path d="M352 685 L300 742 L342 762 L318 790 L434 922 L450 838 Q424 742 392 690Z" fill="#8a6757"/>
<path d="M612 683 L664 742 L622 762 L646 790 L546 921 L526 838 Q548 742 574 688Z" fill="#8a6757"/>
<!-- Manga e pinça da esquerda, com a mão no peito -->
<path d="M176 612 C96 650 66 760 96 826 C120 878 188 890 246 862 L238 772 C214 756 218 706 244 656 Q206 638 176 612Z" fill="#79594b"/>
<g transform="translate(250 812) rotate(66) scale(.82) translate(-1010 -580)" stroke-width="12.2">
<path d="M955 577 Q983 560 991 531 C978 515 970 488 973 457 C976 419 990 393 1018 384 Q1009 428 1030 459 C1046 426 1047 393 1046 353 C1088 373 1110 414 1110 462 C1109 506 1082 540 1044 542 L1048 566 Q1028 600 983 591Z" fill="#f74a00"/>
<path d="M985 494 Q1000 471 1022 460" fill="none"/>
</g>
<path d="M238 774 L248 860" fill="none" stroke-width="32"/>
<path d="M238 774 L248 860" fill="none" stroke="#fff0ce" stroke-width="12"/>
<!-- Manga da direita, erguida, e pinça que segura a lupa -->
<path d="M852 716 L913 566" fill="none" stroke-width="32"/>
<path d="M852 716 L913 566" fill="none" stroke="#666b6c" stroke-width="12"/>
<g transform="translate(866 680) rotate(23) scale(.92) translate(-1030 -459)" stroke-width="10.9">
<path d="M955 577 Q983 560 991 531 C978 515 970 488 973 457 C976 419 990 393 1018 384 Q1009 428 1030 459 C1046 426 1047 393 1046 353 C1088 373 1110 414 1110 462 C1109 506 1082 540 1044 542 L1048 566 Q1028 600 983 591Z" fill="#f74a00"/>
<path d="M985 494 Q1000 471 1022 460" fill="none"/>
</g>
<path d="M746 612 C796 634 826 676 836 714 L896 776 C866 846 784 874 716 828 C686 790 700 716 678 656 Q716 638 746 612Z" fill="#79594b"/>
<path d="M834 712 Q850 752 894 772" fill="none" stroke-width="32"/>
<path d="M834 712 Q850 752 894 772" fill="none" stroke="#fff0ce" stroke-width="12"/>
<circle cx="946" cy="486" r="84" fill="#c5cfd1"/>
<circle cx="946" cy="486" r="62" fill="url(#glass)"/>
<path d="M911 462 Q928 436 955 440" fill="none" stroke="#fff" stroke-width="12"/>
<!-- Interrogação em traço, sem depender de fonte instalada; a borda branca a mantém visível no tema escuro -->
<path d="M742 232 Q746 188 790 188 Q836 190 836 230 Q836 256 808 270 Q790 280 790 304" fill="none" stroke="#fff" stroke-width="42"/>
<circle cx="790" cy="342" r="24" fill="#fff" stroke="none"/>
<path d="M742 232 Q746 188 790 188 Q836 190 836 230 Q836 256 808 270 Q790 280 790 304" fill="none" stroke-width="28" stroke-linecap="butt"/>
<circle cx="790" cy="342" r="17" fill="#1b1c29" stroke="none"/>
</g>
</svg>
"###.to_owned()
}

pub fn salvar_svg(destino: impl AsRef<Path>) -> std::io::Result<()> {
    fs::write(destino, svg())
}
