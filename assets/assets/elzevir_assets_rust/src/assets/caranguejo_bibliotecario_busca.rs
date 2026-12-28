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
<g stroke="#1b1c29" stroke-width="8" stroke-linecap="round" stroke-linejoin="round">
<!-- Estante de madeira: traseira, laterais e prateleiras -->
<path d="M963 108 L1368 41 L1503 65 L1503 926 L1369 970 L963 835Z" fill="#9c5935"/>
<path d="M989 130 L1343 72 L1343 927 L989 813Z" fill="#bc7b4a"/>
<path d="M1020 154 L1316 113 L1316 879 L1020 790Z" fill="#78432e"/>
<path d="M963 335 L1368 334 L1368 359 L963 362Z" fill="#b47a48"/>
<path d="M963 573 L1368 573 L1368 603 L963 595Z" fill="#ad7047"/>
<path d="M1368 41 L1503 65 L1503 926 L1369 970Z" fill="#91502f"/>
<path d="M1368 41 L1368 970" fill="none"/>
<!-- Livros da prateleira superior -->
<path d="M1014 156 L1048 151 L1048 333 L1014 333Z" fill="#c69054"/>
<path d="M1050 151 L1081 147 L1125 309 L1090 317Z" fill="#69a45b"/>
<path d="M1082 147 L1154 150 L1194 310 L1125 309Z" fill="#4d934f"/>
<path d="M1224 165 L1268 164 L1268 334 L1224 334Z" fill="#55a9b8"/>
<path d="M1268 130 L1307 124 L1307 335 L1268 335Z" fill="#3fa26b"/>
<path d="M1307 123 L1340 119 L1340 335 L1307 335Z" fill="#ffd05d"/>
<!-- Livros centrais -->
<path d="M1014 390 L1052 385 L1052 558 L1014 550Z" fill="#377a82"/>
<path d="M1052 385 L1137 380 L1137 549 L1052 558Z" fill="#2f7880"/>
<path d="M1052 385 L1137 380" fill="none" stroke="#e4ebd5" stroke-width="4"/>
<path d="M1268 421 L1302 417 L1302 584 L1268 580Z" fill="#ff8461"/>
<path d="M1302 417 L1342 416 L1342 587 L1302 584Z" fill="#d2a169"/>
<!-- Livros da prateleira inferior -->
<path d="M1015 652 L1045 646 L1045 825 L1015 816Z" fill="#d0a16d"/>
<path d="M1045 645 L1076 647 L1076 833 L1045 825Z" fill="#2da45d"/>
<path d="M1076 647 L1107 644 L1107 841 L1076 833Z" fill="#ffd35a"/>
<path d="M1107 644 L1193 655 L1193 845 L1107 841Z" fill="#e7ad39"/>
<path d="M1229 702 L1264 699 L1264 870 L1229 860Z" fill="#fca062"/>
<path d="M1264 700 L1302 698 L1302 881 L1264 870Z" fill="#5baac4"/>
<path d="M1302 699 L1341 697 L1341 891 L1302 881Z" fill="#39838b"/>
</g>
<!-- Três pares de patas, atrás do corpo: o lado direito espelha o esquerdo -->
<g fill="#f74a00" stroke="#1b1c29" stroke-width="12" stroke-linejoin="round" stroke-linecap="round">
<g>
<path d="M180 789 L89 861 Q73 889 88 946 L121 1012 Q136 1032 140 1002 L138 888 L223 831Z"/>
<path d="M89 861 L138 888" fill="none"/>
<path d="M236 823 L193 903 Q192 940 242 1019 Q262 1040 266 1010 L247 916 L301 853Z"/>
<path d="M193 903 L247 916" fill="none"/>
<path d="M336 850 Q318 905 336 962 Q354 1026 378 1026 Q396 1022 391 996 L396 860Z"/>
</g>
<g transform="matrix(-1 0 0 1 904 0)">
<path d="M180 789 L89 861 Q73 889 88 946 L121 1012 Q136 1032 140 1002 L138 888 L223 831Z"/>
<path d="M89 861 L138 888" fill="none"/>
<path d="M236 823 L193 903 Q192 940 242 1019 Q262 1040 266 1010 L247 916 L301 853Z"/>
<path d="M193 903 L247 916" fill="none"/>
<path d="M336 850 Q318 905 336 962 Q354 1026 378 1026 Q396 1022 391 996 L396 860Z"/>
</g>
</g>
<!-- Cabeça: a mesma carapaça simétrica do caranguejo bibliotecário -->
<g transform="translate(-145 99) scale(.97)">
<path d="
 M316 538
 Q314 525 307 516 Q296 498 310 487 Q320 480 342 477
 Q347 471 338 452 Q327 431 335 424 Q341 420 363 422
 Q382 424 378 406 Q370 381 376 372 Q381 366 401 374
 Q423 384 426 366 L427 344 Q427 322 443 328
 Q470 344 476 334 Q481 325 487 306
 Q494 287 503 297 L520 311 Q531 319 537 303
 L548 283 Q558 266 568 283 L586 298
 Q598 305 607 287 Q622 260 633 277 L650 298
 Q659 305 670 290 Q688 268 699 280 Q705 286 710 302
 Q716 316 730 310 L743 299 Q762 288 766 306
 L771 325 Q775 340 790 335 L803 328
 Q823 321 824 343 L823 360 Q823 378 841 372
 L858 369 Q878 365 873 386 L869 403
 Q868 419 886 420 L902 421 Q918 420 914 438
 L907 460 Q900 477 916 479 L935 485
 Q952 491 941 508 L929 536
 L905 556 Q766 605 627 607 Q467 596 340 551 Z" fill="url(#shell)"/>
<path d="M330 538 C357 413 473 320 594 320 C756 304 876 412 920 536" fill="none" stroke="#ff9018" stroke-width="12" opacity=".82"/>
</g>
<!-- Blazer e braços -->
<g stroke="#1b1c29" stroke-width="11" stroke-linejoin="round" stroke-linecap="round">
<path d="M170 610 Q94 649 109 764 Q126 843 218 860 L435 927 L625 924 Q744 907 789 836 Q815 789 780 699 L753 624 Q671 680 458 686 Q273 682 170 610Z" fill="#79594b"/>
<path d="M177 633 Q109 681 139 770 Q160 806 220 823 L312 845 L314 703Z" fill="#74554b"/>
<path d="M751 644 Q784 684 790 765 Q777 851 666 895 L626 916 L649 705Z" fill="#725147"/>
<!-- camisa e suéter -->
<path d="M416 685 L469 742 L520 765 L575 728 L614 675 L649 708 L626 922 L461 929 L449 800Z" fill="#a39a46"/>
<path d="M414 687 L467 730 L518 760 L570 727 L613 683 L591 744 L520 812 L449 746Z" fill="#f8f0d4"/>
<path d="M451 752 L520 818 L588 748" fill="none" stroke="#d2b96e" stroke-width="13"/>
<!-- gravata -->
<path d="M505 706 L536 708 L553 736 L534 760 L549 801 L522 825 L494 799 L510 759 L490 733Z" fill="#7d1936"/>
<path d="M510 757 L533 760" fill="none" stroke="#46152c" stroke-width="6"/>
<!-- lapelas -->
<path d="M330 654 L402 690 L439 741 L411 757 L449 813 L464 927 L316 903 L331 750 L292 717Z" fill="#78574d"/>
<path d="M645 668 L613 690 L582 745 L607 762 L578 810 L624 917 L707 883 L713 731 L675 724Z" fill="#78574d"/>
<path d="M324 678 L349 715 L320 752 L371 781 M653 684 L631 724 L670 749 L627 779" fill="none"/>
<!-- bolso e caneta -->
<path d="M682 800 L751 782 L757 807 L686 825Z" fill="#4a3432"/>
<path d="M713 783 L720 737 Q722 727 733 733 L731 790" fill="#2b7290"/>
<path d="M721 756 L723 736" fill="none" stroke="#ffd466" stroke-width="5"/>
</g>
<!-- Braço com lupa: a manga sai do ombro e a pinça segura o cabo -->
<g stroke="#1b1c29" stroke-width="11" stroke-linecap="round" stroke-linejoin="round">
<path d="M850 712 L913 566" fill="none" stroke-width="28"/>
<path d="M850 712 L913 566" fill="none" stroke="#666b6c" stroke-width="13"/>
<g transform="translate(866 680) rotate(23) scale(.92) translate(-1030 -459)">
<path d="M955 577 Q983 560 991 531 C978 515 970 488 973 457 C976 419 990 393 1018 384 Q1009 428 1030 459 C1046 426 1047 393 1046 353 C1088 373 1110 414 1110 462 C1109 506 1082 540 1044 542 L1048 566 Q1028 600 983 591 Z" fill="#f74a00"/>
<path d="M985 494 Q1000 471 1022 460 Q1032 455 1036 442" fill="none"/>
</g>
<path d="M753 624 Q800 660 822 712 L886 768 Q858 836 787 832 Q766 818 762 770" fill="#79594b"/>
<path d="M822 712 Q836 752 886 768" fill="none" stroke="#1b1c29" stroke-width="30"/>
<path d="M822 712 Q836 752 886 768" fill="none" stroke="#fff6d8" stroke-width="10"/>
<circle cx="946" cy="486" r="84" fill="#c5cfd1"/>
<circle cx="946" cy="486" r="65" fill="url(#glass)" stroke-width="6"/>
<path d="M911 460 Q930 433 957 438" fill="none" stroke="#ffffff" stroke-width="13"/>
<circle cx="906" cy="474" r="7" fill="#fff" stroke="none"/>
</g>
<!-- Rosto e óculos, no mesmo eixo da cabeça -->
<g stroke="#1b1c29" stroke-linecap="round" stroke-linejoin="round">
<path d="M292 525 L276 525 M632 525 L648 525" fill="none" stroke-width="26"/>
<path d="M430 516 Q462 500 494 516" fill="none" stroke-width="13"/>
<circle cx="364" cy="525" r="68" fill="url(#lens)" stroke-width="13"/>
<circle cx="560" cy="525" r="68" fill="url(#lens)" stroke-width="13"/>
<path d="M320 516 L363 477 M516 516 L559 477" fill="none" stroke="#ffe3d2" stroke-width="17" opacity=".7"/>
<ellipse cx="388" cy="524" rx="25" ry="36" fill="#1b1c29" stroke="none"/>
<ellipse cx="584" cy="524" rx="25" ry="36" fill="#1b1c29" stroke="none"/>
<ellipse cx="397" cy="509" rx="9" ry="11" fill="white" stroke="none"/>
<ellipse cx="593" cy="509" rx="9" ry="11" fill="white" stroke="none"/>
<path d="M436 612 Q464 590 492 612" fill="none" stroke-width="11"/>
</g>
<!-- pinça esquerda, na frente -->
<g stroke="#1b1c29" stroke-width="11" stroke-linejoin="round" stroke-linecap="round">
<path d="M218 745 Q263 735 300 774 Q339 816 374 818 Q355 863 307 877 Q254 890 211 856 Q182 832 189 794Z" fill="#f74a00"/>
<path d="M214 750 Q229 710 257 711 Q293 711 320 747 Q337 769 344 786 Q298 783 276 765 Q266 744 243 748Z" fill="#f74a00"/>
<path d="M185 736 Q198 709 226 712" fill="none" stroke="#fff6d8" stroke-width="15"/>
</g>
<!-- Interrogação em traço, sem depender de fonte instalada -->
<path d="M742 232 Q746 188 790 188 Q836 190 836 230 Q836 256 808 270 Q790 280 790 304" fill="none" stroke="#1b1c29" stroke-width="28"/>
<circle cx="790" cy="342" r="17" fill="#1b1c29"/>
</svg>
"###.to_owned()
}

pub fn salvar_svg(destino: impl AsRef<Path>) -> std::io::Result<()> {
    fs::write(destino, svg())
}
