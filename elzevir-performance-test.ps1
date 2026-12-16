# Elzevir - bateria de desempenho (somente leitura)
# Windows PowerShell 5.1. Faz apenas GET. Nao para, nao reinicia e nao mexe no servidor.
# Texto sem acentos de proposito, para o arquivo funcionar salvo em qualquer codificacao.
#
# Uso (na janela do PowerShell, com o Elzevir ja rodando):
#   $env:ELZEVIR_COOKIE = "elzevir_session=VALOR"     # opcional, para as paginas da equipe
#   powershell -ExecutionPolicy Bypass -File "$HOME\Documents\elzevir-bateria.ps1"
# Opcoes: -Rapido (versao curta), -SemEquipe, -Niveis 1,10,30,60, -PausaFinal 30

param(
    [string]$Base = 'http://127.0.0.1:7390',
    [string]$Cookie = '',
    [int[]]$Niveis = @(1, 10, 30, 60),
    [int]$PausaFinal = 30,
    [int]$PausaNivel = 3,
    [switch]$Rapido,
    [switch]$SemEquipe
)

$ErrorActionPreference = 'Stop'
$Inv = [Globalization.CultureInfo]::InvariantCulture
$Base = $Base.TrimEnd('/')

if ($Rapido) {
    $Niveis = @(1, 10, 30)
    if ($PausaFinal -gt 10) { $PausaFinal = 10 }
}

# ---------------------------------------------------------------- utilitarios
function N([double]$x, [string]$fmt) {
    if (-not $fmt) { $fmt = '0.0' }
    return $x.ToString($fmt, $Inv)
}

function Pct([double[]]$sorted, [double]$p) {
    if ($sorted.Length -eq 0) { return 0.0 }
    $i = [int]([math]::Ceiling($p * $sorted.Length)) - 1
    if ($i -lt 0) { $i = 0 }
    return $sorted[$i]
}

function Write-Line([IO.StreamWriter]$w, [object[]]$cols) {
    $parts = foreach ($c in $cols) {
        $s = [string]$c
        if ($s -match '[",\r\n]') { '"' + $s.Replace('"', '""') + '"' } else { $s }
    }
    $w.WriteLine(($parts -join ','))
    $w.Flush()
}

$Curl = (Get-Command curl.exe -ErrorAction Stop).Source
$verLine = (& $Curl --version | Select-Object -First 1)
$curlVer = [version]'0.0'
if ($verLine -match 'curl (\d+)\.(\d+)\.(\d+)') {
    $curlVer = [version]('{0}.{1}.{2}' -f $Matches[1], $Matches[2], $Matches[3])
}
if ($curlVer -lt [version]'7.66.0') {
    Write-Host "O curl.exe deste Windows ($verLine) nao tem o modo paralelo (-Z). Atualize o Windows ou o curl e rode de novo." -ForegroundColor Red
    exit 1
}
$Immediate = ''
if ($curlVer -ge [version]'7.68.0') { $Immediate = ' --parallel-immediate' }

# Cookie da equipe: parametro, variavel de ambiente ou variavel $cookie da sessao.
if (-not $Cookie) { $Cookie = $env:ELZEVIR_COOKIE }
if (-not $Cookie) {
    $v = Get-Variable -Name cookie -Scope Global -ErrorAction SilentlyContinue
    if ($v) { $Cookie = [string]$v.Value }
}
if ($Cookie) {
    $Cookie = $Cookie.Trim()
    if ($Cookie -notmatch '=') { $Cookie = 'elzevir_session=' + $Cookie }
}
if ($SemEquipe) { $Cookie = '' }

function Get-Page([string]$path, [bool]$staff, [bool]$hx) {
    $tmp = [IO.Path]::GetTempFileName()
    $a = @('-s', '-o', $tmp, '-w', '%{http_code}', '--max-time', '120')
    if ($staff -and $Cookie) { $a += @('-H', ('Cookie: ' + $Cookie)) }
    if ($hx) { $a += @('-H', 'HX-Request: true') }
    $a += ($Base + $path)
    $code = [string](& $Curl @a)
    $html = ''
    if (Test-Path $tmp) {
        $html = [IO.File]::ReadAllText($tmp, [Text.Encoding]::UTF8)
        Remove-Item $tmp -Force -ErrorAction SilentlyContinue
    }
    return New-Object PSObject -Property @{ Code = $code.Trim(); Html = $html }
}

function Find-All([string]$html, [string]$pattern, [int]$max) {
    $list = New-Object 'System.Collections.Generic.List[string]'
    foreach ($m in [regex]::Matches($html, $pattern)) {
        $v = [System.Net.WebUtility]::HtmlDecode($m.Groups[1].Value)
        if (-not $list.Contains($v)) { $list.Add($v) }
        if ($max -gt 0 -and $list.Count -ge $max) { break }
    }
    return , $list
}

function Add-Unique($list, $items, [int]$max) {
    foreach ($i in $items) {
        if ($list.Count -ge $max) { break }
        if (-not $list.Contains($i)) { $list.Add($i) }
    }
}

# Processo do servidor: quem escuta a porta; se nao der, o elzevir* com mais memoria.
function Find-ServerPid {
    $port = ([Uri]$Base).Port
    try {
        $c = Get-NetTCPConnection -LocalPort $port -State Listen -ErrorAction Stop | Select-Object -First 1
        if ($c) { return [int]$c.OwningProcess }
    } catch { }
    $p = Get-Process | Where-Object { $_.Name -like 'elzevir*' } | Sort-Object WorkingSet64 -Descending | Select-Object -First 1
    if ($p) { return $p.Id }
    return 0
}

function Get-Mem {
    if (-not $script:ServerPid) { return $null }
    $p = Get-Process -Id $script:ServerPid -ErrorAction SilentlyContinue
    if (-not $p) { return $null }
    return New-Object PSObject -Property @{
        WS   = [math]::Round($p.WorkingSet64 / 1MB, 1)
        Priv = [math]::Round($p.PrivateMemorySize64 / 1MB, 1)
        Thr  = $p.Threads.Count
        Hnd  = $p.HandleCount
        Cpu  = $p.TotalProcessorTime.TotalSeconds
    }
}

# ---------------------------------------------------------------- preparacao
$Docs = [Environment]::GetFolderPath('MyDocuments')
$Stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$OutDir = Join-Path $Docs ('Elzevir-bateria-' + $Stamp)
New-Item -ItemType Directory -Path $OutDir -Force | Out-Null
$TmpDir = Join-Path $env:TEMP ('elz-bateria-' + $Stamp)
New-Item -ItemType Directory -Path $TmpDir -Force | Out-Null

$Enc = New-Object System.Text.UTF8Encoding($false)
$wReq = New-Object IO.StreamWriter((Join-Path $OutDir 'requisicoes.csv'), $false, $Enc)
$wRes = New-Object IO.StreamWriter((Join-Path $OutDir 'resultados.csv'), $false, $Enc)
$wMem = New-Object IO.StreamWriter((Join-Path $OutDir 'memoria.csv'), $false, $Enc)
Write-Line $wReq @('cenario', 'nivel', 'caminho', 'status', 'total_ms', 'ttfb_ms', 'bytes')
Write-Line $wRes @('cenario', 'grupo', 'descricao', 'nivel', 'requisicoes', 'ok_2xx', 'redir_3xx', 'erro_4xx', 'erro_5xx', 'falha_conexao',
    'duracao_s', 'req_por_s', 'mediana_ms', 'p90_ms', 'p95_ms', 'p99_ms', 'max_ms', 'ttfb_mediana_ms', 'ttfb_p95_ms',
    'bytes_medio', 'bytes_max', 'mb_total', 'cpu_ms_por_req', 'cpu_pct_media',
    'priv_antes_mb', 'priv_pico_mb', 'priv_depois_mb', 'ws_pico_mb', 'threads_pico', 'mb_por_conexao')
Write-Line $wMem @('hora', 'momento', 'cenario', 'nivel', 'working_set_mb', 'privada_mb', 'threads', 'handles', 'cpu_s')

$Resumo = New-Object 'System.Collections.Generic.List[string]'
function Say([string]$s, [string]$color) {
    if ($color) { Write-Host $s -ForegroundColor $color } else { Write-Host $s }
    $Resumo.Add($s)
}

function Mark([string]$moment, [string]$sc, [string]$lvl) {
    $m = Get-Mem
    if ($m) {
        Write-Line $wMem @((Get-Date -Format 'HH:mm:ss.fff'), $moment, $sc, $lvl, (N $m.WS), (N $m.Priv), $m.Thr, $m.Hnd, (N $m.Cpu '0.00'))
    }
    return $m
}

Say ("Elzevir - bateria de desempenho, " + (Get-Date -Format 'dd/MM/yyyy HH:mm'))
Say ("Servidor: $Base   curl: $verLine")
try {
    $cpuName = (Get-CimInstance Win32_Processor | Select-Object -First 1).Name
    $ramGb = [math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB, 1)
    Say ("Maquina: $cpuName, $([Environment]::ProcessorCount) processadores logicos, $ramGb GB de RAM")
} catch { }

$home0 = Get-Page '/' $false $false
if ($home0.Code -notmatch '^2') {
    Say "O Elzevir nao respondeu em $Base (status $($home0.Code)). Abra o Elzevir do jeito de sempre e rode o script de novo. Este script nunca inicia nem para o servidor." 'Red'
    exit 1
}
$ServerPid = Find-ServerPid
if (-not $ServerPid) { Say 'Nao achei o processo do servidor; os numeros de memoria vao ficar vazios.' 'Yellow' }
else {
    $sp = Get-Process -Id $ServerPid
    Say ("Processo do servidor: $($sp.Name) (PID $ServerPid)")
}

$Staff = $false
if ($Cookie) {
    $t = Get-Page '/equipe' $true $false
    if ($t.Code -match '^2') { $Staff = $true; Say 'Sessao da equipe: ok.' }
    else { Say "A sessao da equipe nao foi aceita (status $($t.Code)). Sigo so com o catalogo publico." 'Yellow' }
} else {
    Say 'Sem cookie da equipe: sigo so com o catalogo publico.' 'Yellow'
}

# ---------------------------------------------------------------- coleta de enderecos
Write-Host 'Coletando enderecos reais do acervo...'
$Broad  = @('a', 'de', 'o', 'da', 'e', 'historia', 'brasil', 'vida')
$Narrow = @('dom casmurro', 'machado de assis', 'pequeno principe', 'poemas', 'harry potter', 'parana')
$None   = @('xyzqwkj', 'machdo de asis', 'literatrua brasileria')

$Records = New-Object 'System.Collections.Generic.List[string]'
$Covers  = New-Object 'System.Collections.Generic.List[string]'
$PubFacets = New-Object 'System.Collections.Generic.List[string]'
foreach ($q in ($Broad + $Narrow)) {
    $pg = Get-Page ('/search?q=' + [Uri]::EscapeDataString($q)) $false $false
    Add-Unique $Records (Find-All $pg.Html 'href="(/record/[0-9]+)"' 0) 60
    Add-Unique $Covers (Find-All $pg.Html '(?:src|data-src)="(/capa/[^"]+)"' 0) 40
    Add-Unique $PubFacets (Find-All $pg.Html 'href="(/search\?[^"]*?(?:\?|&amp;|&)f=[^"]*)"' 0) 30
}
$RecIds = @($Records | ForEach-Object { $_.Substring(8) })
Say ("Coletados: $($Records.Count) registros, $($Covers.Count) capas, $($PubFacets.Count) filtros do catalogo publico.")

$Inst = New-Object 'System.Collections.Generic.List[string]'
$Works = New-Object 'System.Collections.Generic.List[string]'
$Agents = New-Object 'System.Collections.Generic.List[string]'
$Subjects = New-Object 'System.Collections.Generic.List[string]'
$Batches = New-Object 'System.Collections.Generic.List[string]'
$StaffFacets = New-Object 'System.Collections.Generic.List[string]'
$Patrons = New-Object 'System.Collections.Generic.List[string]'
if ($Staff) {
    foreach ($q in ($Broad + $Narrow)) {
        $pg = Get-Page ('/equipe/acervo?q=' + [Uri]::EscapeDataString($q)) $true $false
        Add-Unique $Inst (Find-All $pg.Html '/equipe/acervo/instancia/([0-9]+)' 0) 60
        Add-Unique $Works (Find-All $pg.Html '/equipe/acervo/obra/([0-9]+)' 0) 40
        Add-Unique $Agents (Find-All $pg.Html '/equipe/acervo/autoridade/([0-9]+)' 0) 30
        Add-Unique $Subjects (Find-All $pg.Html '/equipe/acervo/assunto/([0-9]+)' 0) 30
        Add-Unique $StaffFacets (Find-All $pg.Html 'href="(/equipe/acervo\?[^"]*?(?:\?|&amp;|&)f=[^"]*)"' 0) 20
    }
    # Lotes do scroll infinito: segue a cadeia "proximo lote" de duas buscas amplas.
    foreach ($q in @('a', 'de')) {
        $pg = Get-Page ('/equipe/acervo?q=' + $q) $true $false
        for ($k = 0; $k -lt 6; $k++) {
            $next = Find-All $pg.Html 'hx-get="([^"]*(?:\?|&amp;|&)(?:from|after)=[^"]*)"' 1
            if ($next.Count -eq 0) { break }
            $u = $next[0]
            if ($Batches.Contains($u)) { break }
            $Batches.Add($u)
            $pg = Get-Page $u $true $true
        }
    }
    $pg = Get-Page '/equipe/acervo' $true $false
    for ($k = 0; $k -lt 4; $k++) {
        $next = Find-All $pg.Html 'hx-get="([^"]*(?:\?|&amp;|&)(?:from|after)=[^"]*)"' 1
        if ($next.Count -eq 0) { break }
        $u = $next[0]
        if ($Batches.Contains($u)) { break }
        $Batches.Add($u)
        $pg = Get-Page $u $true $true
    }
    foreach ($q in @('a', 'e', 'silva', 'maria')) {
        $pg = Get-Page ('/equipe/leitores?q=' + $q) $true $false
        Add-Unique $Patrons (Find-All $pg.Html '/equipe/leitores/([0-9]+)' 0) 20
    }
    Say ("Coletados na equipe: $($Inst.Count) instancias, $($Works.Count) obras, $($Agents.Count) autoridades de nome, $($Subjects.Count) assuntos, $($Batches.Count) lotes do scroll, $($StaffFacets.Count) filtros, $($Patrons.Count) leitores.")
}

# ---------------------------------------------------------------- cenarios
function Enc([string]$s) { return [Uri]::EscapeDataString($s) }
$Scen = New-Object 'System.Collections.Generic.List[object]'
function Add-Scen([string]$id, [string]$grupo, [string]$desc, [string[]]$urls, [bool]$hx, [double]$peso, [int]$maxNivel) {
    $u = @($urls | Where-Object { $_ })
    if ($u.Count -eq 0) { Say ("Cenario $id pulado: sem enderecos coletados.") 'Yellow'; return }
    $Scen.Add((New-Object PSObject -Property @{ Id = $id; Grupo = $grupo; Desc = $desc; Urls = $u; Hx = $hx; Peso = $peso; Max = $maxNivel }))
}

$recSample = @($RecIds | Select-Object -First 40)

Add-Scen 'P01' 'publico' 'Pagina inicial do catalogo' @('/') $false 1 60
Add-Scen 'P02' 'publico' 'Busca ampla, pagina 1' @($Broad | ForEach-Object { '/search?q=' + (Enc $_) }) $false 1 60
Add-Scen 'P03' 'publico' 'Busca estreita' @($Narrow | ForEach-Object { '/search?q=' + (Enc $_) }) $false 1 60
Add-Scen 'P04' 'publico' 'Busca sem resultado (corretor ortografico)' @($None | ForEach-Object { '/search?q=' + (Enc $_) }) $false 1 60
Add-Scen 'P05' 'publico' 'Catalogo inteiro, sem palavras (contagem em cache)' @('/search?q=', '/search') $false 1 60
Add-Scen 'P06' 'publico' 'Paginacao profunda (paginas 2 a 40)' @(2..40 | ForEach-Object { '/search?q=a&page=' + $_ }) $false 1 60
Add-Scen 'P07' 'publico' 'Busca com filtro de faceta' @($PubFacets) $false 1 60
Add-Scen 'P08' 'publico' 'Busca ampla com ordenacao' @('newest', 'date', 'title', 'author', 'date-asc' | ForEach-Object { '/search?q=a&sort=' + $_ }) $false 1 60
Add-Scen 'P09' 'publico' 'Busca so com filtro de ano' @('/search?q=&year_from=1970&year_to=1990', '/search?q=a&year_from=2000&year_to=2020') $false 1 60
Add-Scen 'P10' 'publico' 'Contagem ao vivo do painel avancado' @($Broad | ForEach-Object { '/search/contagem?q=' + (Enc $_) }) $false 1 60
Add-Scen 'P11' 'publico' 'Resultados parciais via htmx' @($Broad | ForEach-Object { '/search?q=' + (Enc $_) }) $true 1 60
Add-Scen 'P12' 'publico' 'Pagina do registro' @($Records | Select-Object -First 40) $false 1 60
Add-Scen 'P13' 'publico' 'Exportar registro (RIS, BibTeX, MODS, DC)' @($recSample | ForEach-Object { $id = $_; 'ris', 'bibtex', 'mods', 'dc' | ForEach-Object { "/record/$id/export?format=$_" } }) $false 0.5 30
Add-Scen 'P14' 'publico' 'Enderecos do Koha (busca e detalhe)' (@($Broad | ForEach-Object { '/cgi-bin/koha/opac-search.pl?q=' + (Enc $_) }) + @($recSample | Select-Object -First 10 | ForEach-Object { '/cgi-bin/koha/opac-detail.pl?biblionumber=' + $_ })) $false 1 60
Add-Scen 'P15' 'publico' 'Capas' @($Covers) $false 1 60
Add-Scen 'P16' 'publico' 'Arquivos estaticos (CSS e JS)' @('/static/elzevir.css', '/static/htmx.min.js', '/static/elzevir-opac.js', '/static/elzevir-icons.svg', '/static/elzevir-theme.js') $false 1 60
Add-Scen 'P17' 'publico' 'SRU e OAI-PMH' @('/sru?operation=explain&version=1.2', '/sru?operation=searchRetrieve&version=1.2&query=a&maximumRecords=10', '/sru?operation=searchRetrieve&version=1.2&query=brasil&maximumRecords=50', '/oai?verb=Identify', '/oai?verb=ListIdentifiers&metadataPrefix=oai_dc', '/oai?verb=ListRecords&metadataPrefix=oai_dc', '/oai?verb=ListRecords&metadataPrefix=marcxml') $false 0.5 30

if ($Staff) {
    $i20 = @($Inst | Select-Object -First 20)
    Add-Scen 'S01' 'equipe' 'Painel da equipe' @('/equipe') $false 1 60
    Add-Scen 'S02' 'equipe' 'Acervo sem busca (navegacao)' @('/equipe/acervo') $false 0.5 60
    Add-Scen 'S03' 'equipe' 'Busca da equipe ampla, pagina inteira' @($Broad | ForEach-Object { '/equipe/acervo?q=' + (Enc $_) }) $false 0.34 60
    Add-Scen 'S04' 'equipe' 'Busca da equipe estreita, pagina inteira' @($Narrow | ForEach-Object { '/equipe/acervo?q=' + (Enc $_) }) $false 0.5 60
    Add-Scen 'S05' 'equipe' 'Lotes do scroll infinito (htmx)' @($Batches) $true 0.34 60
    Add-Scen 'S06' 'equipe' 'Busca da equipe com faceta' (@($StaffFacets) + @('/equipe/acervo?q=a&f=language%3Apor', '/equipe/acervo?q=&f=language%3Apor&sort=newest')) $false 0.34 60
    Add-Scen 'S07' 'equipe' 'Busca avancada da equipe' @('/equipe/acervo?q=machado&in=author&m=start&in2=subject&m2=all&op2=not&q2=teatro&f=language%3Apor', '/equipe/acervo?q=machado&in=author&m=start&in2=any&m2=phrase&op2=or&q2=contos&in3=subject&m3=all&op3=not&q3=teatro', '/equipe/acervo?q=a&f=language%3Apor&year_from=1970&year_to=1990') $false 0.34 60
    Add-Scen 'S08' 'equipe' 'Contagem ao vivo do painel da equipe' @($Broad | ForEach-Object { '/equipe/acervo/contagem?q=' + (Enc $_) }) $false 1 60
    Add-Scen 'S09' 'equipe' 'Grade de exemplares da instancia' @($Inst | ForEach-Object { "/equipe/acervo/instancia/$_/exemplares" }) $false 1 60
    Add-Scen 'S10' 'equipe' 'Detalhes da instancia (resumo, campos, partes, historico)' @($i20 | ForEach-Object { $id = $_; 'resumo', 'campos', 'partes', 'historico' | ForEach-Object { "/equipe/acervo/instancia/$id/$_" } }) $false 1 60
    Add-Scen 'S11' 'equipe' 'Exportacoes da instancia (MARC, BIBFRAME, citacao, ficha)' @($i20 | ForEach-Object { $id = $_; "/equipe/acervo/instancia/$id/marc", "/equipe/acervo/instancia/$id/bibframe", "/equipe/acervo/instancia/$id/citacao?format=ris", "/equipe/acervo/instancia/$id/ficha" }) $false 0.5 30
    Add-Scen 'S12' 'equipe' 'Ficha catalografica em PDF' @($i20 | Select-Object -First 10 | ForEach-Object { "/equipe/acervo/instancia/$_/ficha.pdf" }) $false 0.2 10
    Add-Scen 'S13' 'equipe' 'Obra: historico e obras ligadas' @($Works | Select-Object -First 20 | ForEach-Object { $id = $_; "/equipe/acervo/obra/$id/historico", "/equipe/acervo/obra/$id/obras" }) $false 1 60
    Add-Scen 'S14' 'equipe' 'Autoridades: campos e obras' (@($Agents | ForEach-Object { "/equipe/acervo/autoridade/$_/campos"; "/equipe/acervo/autoridade/$_/obras" }) + @($Subjects | ForEach-Object { "/equipe/acervo/assunto/$_/campos"; "/equipe/acervo/assunto/$_/obras" })) $false 1 60
    Add-Scen 'S15' 'equipe' 'Listas de autoridades (duplicadas, sem uso, ligar)' @('/equipe/acervo/autoridades/duplicadas', '/equipe/acervo/autoridades/sem-uso', '/equipe/acervo/autoridades/ligar') $false 0.1 10
    Add-Scen 'S16' 'equipe' 'Leitores: busca e ficha do leitor' (@('a', 'e', 'silva', 'maria' | ForEach-Object { '/equipe/leitores?q=' + $_ }) + @($Patrons | ForEach-Object { "/equipe/leitores/$_" })) $false 1 60
    Add-Scen 'S17' 'equipe' 'Circulacao (devolucao, separar, transferencias, avisos)' @('/equipe/circulacao/devolucao', '/equipe/circulacao/separar', '/equipe/circulacao/transferencias', '/equipe/circulacao/avisos') $false 0.5 30
    Add-Scen 'S18' 'equipe' 'Relatorios (emprestimos e devolucoes)' @('/equipe/relatorios', '/equipe/relatorios/emprestimos', '/equipe/relatorios/devolucoes') $false 0.2 10
    Add-Scen 'S19' 'equipe' 'Enderecos do Koha da equipe' (@($Broad | ForEach-Object { '/cgi-bin/koha/catalogue/search.pl?q=' + (Enc $_) }) + @($recSample | Select-Object -First 10 | ForEach-Object { '/cgi-bin/koha/catalogue/detail.pl?biblionumber=' + $_ })) $false 1 60
    Add-Scen 'S20' 'equipe' 'Arquivos estaticos da equipe' @('/static/elzevir-staff.js', '/static/elzevir-catalog.js', '/static/elzevir-advanced.js', '/static/elzevir-card.js') $false 1 60

    # Uso misto, como um dia movimentado: muito catalogo publico e a equipe trabalhando junto.
    $mix = New-Object 'System.Collections.Generic.List[string]'
    for ($k = 0; $k -lt 10; $k++) {
        $mix.Add('/search?q=' + (Enc $Broad[$k % $Broad.Count]))
        $mix.Add('/search?q=' + (Enc $Narrow[$k % $Narrow.Count]))
        if ($Records.Count -gt 0) { $mix.Add($Records[$k % $Records.Count]); $mix.Add($Records[($k + 7) % $Records.Count]) }
        if ($Covers.Count -gt 0) { $mix.Add($Covers[$k % $Covers.Count]) }
        if ($k % 2 -eq 0) { $mix.Add('/equipe/acervo?q=' + (Enc $Narrow[$k % $Narrow.Count])) }
        if ($k % 3 -eq 0 -and $Batches.Count -gt 0) { $mix.Add($Batches[$k % $Batches.Count]) }
        if ($Inst.Count -gt 0) { $mix.Add('/equipe/acervo/instancia/' + $Inst[$k % $Inst.Count] + '/exemplares') }
    }
    Add-Scen 'M01' 'misto' 'Uso misto (publico + equipe)' @($mix) $false 1 60
} else {
    $mix = New-Object 'System.Collections.Generic.List[string]'
    for ($k = 0; $k -lt 10; $k++) {
        $mix.Add('/search?q=' + (Enc $Broad[$k % $Broad.Count]))
        $mix.Add('/search?q=' + (Enc $Narrow[$k % $Narrow.Count]))
        if ($Records.Count -gt 0) { $mix.Add($Records[$k % $Records.Count]) }
        if ($Covers.Count -gt 0) { $mix.Add($Covers[$k % $Covers.Count]) }
    }
    Add-Scen 'M01' 'misto' 'Uso misto do catalogo publico' @($mix) $false 1 60
}

$BaseCount = @{ 1 = 30; 10 = 200; 30 = 600; 60 = 1200 }
function Get-Count([int]$level, [double]$peso) {
    $b = $BaseCount[$level]
    if (-not $b) { $b = 20 * $level }
    $n = [int][math]::Ceiling($b * $peso)
    if ($Rapido) { $n = [int][math]::Ceiling($n / 2) }
    $min = 2 * $level
    if ($level -eq 1) { $min = 10 }
    if ($n -lt $min) { $n = $min }
    return $n
}

# ---------------------------------------------------------------- execucao
$Results = New-Object 'System.Collections.Generic.List[object]'
$Aborted = $false

function Invoke-Level($sc, [int]$level) {
    $n = Get-Count $level $sc.Peso
    $cfg = Join-Path $TmpDir ($sc.Id + '-' + $level + '.cfg')
    $out = Join-Path $TmpDir ($sc.Id + '-' + $level + '.out')
    $err = Join-Path $TmpDir ($sc.Id + '-' + $level + '.err')
    $lines = New-Object 'System.Collections.Generic.List[string]'
    $lines.Add('write-out = "%{url_effective}\t%{http_code}\t%{time_total}\t%{time_starttransfer}\t%{size_download}\n"')
    $lines.Add('max-time = 120')
    $lines.Add('connect-timeout = 10')
    if ($sc.Grupo -ne 'publico' -and $Staff) { $lines.Add('header = "Cookie: ' + $Cookie + '"') }
    if ($sc.Hx) { $lines.Add('header = "HX-Request: true"') }
    for ($i = 0; $i -lt $n; $i++) {
        $lines.Add('url = "' + $Base + $sc.Urls[$i % $sc.Urls.Count] + '"')
        $lines.Add('output = "NUL"')
    }
    [IO.File]::WriteAllLines($cfg, $lines, $Enc)

    $before = Mark 'antes do nivel' $sc.Id $level
    $cpu0 = 0.0; if ($before) { $cpu0 = $before.Cpu }
    $peakPriv = 0.0; $peakWS = 0.0; $peakThr = 0
    $argLine = '-s -Z --parallel-max ' + $level + $Immediate + ' -K "' + $cfg + '"'
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $p = Start-Process -FilePath $Curl -ArgumentList $argLine -NoNewWindow -PassThru -RedirectStandardOutput $out -RedirectStandardError $err
    $tick = 0
    while (-not $p.HasExited) {
        $m = Get-Mem
        if ($m) {
            if ($m.Priv -gt $peakPriv) { $peakPriv = $m.Priv }
            if ($m.WS -gt $peakWS) { $peakWS = $m.WS }
            if ($m.Thr -gt $peakThr) { $peakThr = $m.Thr }
            if ($tick % 4 -eq 0) {
                Write-Line $wMem @((Get-Date -Format 'HH:mm:ss.fff'), 'durante', $sc.Id, $level, (N $m.WS), (N $m.Priv), $m.Thr, $m.Hnd, (N $m.Cpu '0.00'))
            }
        }
        $tick++
        Start-Sleep -Milliseconds 250
    }
    $p.WaitForExit()
    $sw.Stop()
    $after = Mark 'depois do nivel' $sc.Id $level
    if ($after) {
        if ($after.Priv -gt $peakPriv) { $peakPriv = $after.Priv }
        if ($after.WS -gt $peakWS) { $peakWS = $after.WS }
        if ($after.Thr -gt $peakThr) { $peakThr = $after.Thr }
    }

    $tot = New-Object 'System.Collections.Generic.List[double]'
    $tfb = New-Object 'System.Collections.Generic.List[double]'
    $sizes = New-Object 'System.Collections.Generic.List[double]'
    $c2 = 0; $c3 = 0; $c4 = 0; $c5 = 0; $c0 = 0
    if (Test-Path $out) {
        foreach ($ln in [IO.File]::ReadAllLines($out)) {
            $f = $ln.Split("`t")
            if ($f.Count -lt 5) { continue }
            $code = $f[1].Trim()
            $tt = [double]::Parse($f[2].Replace(',', '.'), $Inv) * 1000.0
            $tf = [double]::Parse($f[3].Replace(',', '.'), $Inv) * 1000.0
            $sz = [double]::Parse($f[4].Trim(), $Inv)
            $path = $f[0]
            if ($path.StartsWith($Base)) { $path = $path.Substring($Base.Length) }
            Write-Line $wReq @($sc.Id, $level, $path, $code, (N $tt '0.0'), (N $tf '0.0'), (N $sz '0'))
            switch -regex ($code) {
                '^2' { $c2++ }
                '^3' { $c3++ }
                '^4' { $c4++ }
                '^5' { $c5++ }
                default { $c0++ }
            }
            if ($code -match '^[23]') { $tot.Add($tt); $tfb.Add($tf); $sizes.Add($sz) }
        }
    }
    $count = $c2 + $c3 + $c4 + $c5 + $c0
    $missing = $n - $count
    if ($missing -gt 0) { $c0 += $missing; $count = $n }
    $a = $tot.ToArray(); [Array]::Sort($a)
    $b = $tfb.ToArray(); [Array]::Sort($b)
    $secs = $sw.Elapsed.TotalSeconds
    $bytesAvg = 0.0; $bytesMax = 0.0; $bytesSum = 0.0
    foreach ($s in $sizes) { $bytesSum += $s; if ($s -gt $bytesMax) { $bytesMax = $s } }
    if ($sizes.Count -gt 0) { $bytesAvg = $bytesSum / $sizes.Count }
    $cpuMs = 0.0; $cpuPct = 0.0
    if ($before -and $after -and $count -gt 0) {
        $cpuMs = ($after.Cpu - $cpu0) * 1000.0 / $count
        if ($secs -gt 0) { $cpuPct = ($after.Cpu - $cpu0) / $secs / [Environment]::ProcessorCount * 100.0 }
    }
    $privBefore = 0.0; if ($before) { $privBefore = $before.Priv }
    $privAfter = 0.0; if ($after) { $privAfter = $after.Priv }
    $perConn = 0.0
    if ($level -gt 0 -and $peakPriv -gt 0) { $perConn = ($peakPriv - $privBefore) / $level }
    $r = New-Object PSObject -Property @{
        Id = $sc.Id; Grupo = $sc.Grupo; Desc = $sc.Desc; Nivel = $level; N = $count
        C2 = $c2; C3 = $c3; C4 = $c4; C5 = $c5; C0 = $c0; Secs = $secs; Rps = $(if ($secs -gt 0) { $count / $secs } else { 0 })
        Med = (Pct $a 0.5); P90 = (Pct $a 0.9); P95 = (Pct $a 0.95); P99 = (Pct $a 0.99); Max = (Pct $a 1.0)
        TMed = (Pct $b 0.5); TP95 = (Pct $b 0.95)
        BAvg = $bytesAvg; BMax = $bytesMax; MB = $bytesSum / 1MB; CpuMs = $cpuMs; CpuPct = $cpuPct
        PrivBefore = $privBefore; PeakPriv = $peakPriv; PrivAfter = $privAfter; PeakWS = $peakWS; PeakThr = $peakThr; PerConn = $perConn
    }
    Write-Line $wRes @($r.Id, $r.Grupo, $r.Desc, $r.Nivel, $r.N, $r.C2, $r.C3, $r.C4, $r.C5, $r.C0,
        (N $r.Secs '0.00'), (N $r.Rps '0.0'), (N $r.Med), (N $r.P90), (N $r.P95), (N $r.P99), (N $r.Max), (N $r.TMed), (N $r.TP95),
        (N $r.BAvg '0'), (N $r.BMax '0'), (N $r.MB '0.0'), (N $r.CpuMs '0.00'), (N $r.CpuPct '0.0'),
        (N $r.PrivBefore), (N $r.PeakPriv), (N $r.PrivAfter), (N $r.PeakWS), $r.PeakThr, (N $r.PerConn '0.00'))
    Remove-Item $cfg -Force -ErrorAction SilentlyContinue
    return $r
}

# Alocador por dentro (so mostra contadores se o servidor foi compilado com alloc-count).
if ($Staff) {
    $j = Get-Page '/equipe/admin/memory' $true $false
    if ($j.Code -match '^2') { [IO.File]::WriteAllText((Join-Path $OutDir 'alocador-inicio.json'), $j.Html, $Enc) }
}

try {
Write-Host ''
Write-Host 'Esperando 30 s com o servidor parado para medir a memoria em repouso...'
Start-Sleep -Seconds 30
$idle = Mark 'repouso inicial' '' ''
if ($idle) { Say ("Repouso inicial: memoria propria $($idle.Priv) MB, working set $($idle.WS) MB, $($idle.Thr) threads.") }

$total = $Scen.Count
$idx = 0
foreach ($sc in $Scen) {
    $idx++
    if ($Aborted) { break }
    Write-Host ''
    Write-Host ("[$idx/$total] $($sc.Id) - $($sc.Desc)") -ForegroundColor Cyan
    foreach ($lvl in $Niveis) {
        if ($lvl -gt $sc.Max) { continue }
        $r = Invoke-Level $sc $lvl
        $Results.Add($r)
        $fail = $r.C0 + $r.C5
        Write-Host ("   {0,3} simultaneos: {1,5} req em {2,6} s = {3,7} req/s | mediana {4,6} ms, p95 {5,6} ms, max {6,7} ms | {7,6} KB/resp | memoria pico {8,6} MB | erros {9}" -f `
            $lvl, $r.N, (N $r.Secs '0.0'), (N $r.Rps '0.0'), (N $r.Med '0'), (N $r.P95 '0'), (N $r.Max '0'), (N ($r.BAvg / 1KB) '0.0'), (N $r.PeakPriv '0'), $fail)
        if ($ServerPid -and -not (Get-Process -Id $ServerPid -ErrorAction SilentlyContinue)) {
            Say 'O processo do servidor sumiu durante o teste. Parei a bateria aqui. Os arquivos ate agora foram salvos.' 'Red'
            $Aborted = $true; break
        }
        if ($r.N -gt 0 -and ($fail / $r.N) -gt 0.2) {
            Say ("   $($sc.Id): mais de 20% de falhas com $lvl simultaneos; nao subo mais este cenario.") 'Yellow'
            break
        }
        if ($r.P95 -gt 15000) {
            Say ("   $($sc.Id): p95 acima de 15 s com $lvl simultaneos; nao subo mais este cenario.") 'Yellow'
            break
        }
        Start-Sleep -Seconds $PausaNivel
    }
    if ($Aborted) { break }
    Write-Host ("   aguardando $PausaFinal s para ver a memoria voltar...")
    Start-Sleep -Seconds $PausaFinal
    $rest = Mark ('repouso ' + $PausaFinal + 's depois') $sc.Id ''
    if ($rest) { Write-Host ("   depois do repouso: memoria propria $($rest.Priv) MB, $($rest.Thr) threads") }
    # Saude: o servidor ainda responde?
    $ok = $false
    for ($k = 0; $k -lt 3; $k++) {
        $h = Get-Page '/' $false $false
        if ($h.Code -match '^2') { $ok = $true; break }
        Start-Sleep -Seconds 10
    }
    if (-not $ok) {
        Say 'O servidor parou de responder. Parei a bateria aqui; os arquivos ate agora foram salvos. Este script nao para nem reinicia o Elzevir.' 'Red'
        $Aborted = $true
    }
}

if ($Staff) {
    $j = Get-Page '/equipe/admin/memory' $true $false
    if ($j.Code -match '^2') { [IO.File]::WriteAllText((Join-Path $OutDir 'alocador-fim.json'), $j.Html, $Enc) }
}
$end = Mark 'fim' '' ''

# ---------------------------------------------------------------- resumo
Say ''
Say 'RESUMO POR CENARIO E NIVEL (tempos em ms; memoria = memoria propria do processo, em MB)'
Say ('{0,-4} {1,4} {2,6} {3,8} {4,7} {5,7} {6,7} {7,7} {8,9} {9,9} {10,8} {11,8} {12,6}  {13}' -f 'id', 'sim', 'req', 'req/s', 'med', 'p95', 'p99', 'max', 'KB/resp', 'cpu ms/r', 'pico MB', 'MB/conex', 'erros', 'descricao')
foreach ($r in $Results) {
    Say ('{0,-4} {1,4} {2,6} {3,8} {4,7} {5,7} {6,7} {7,7} {8,9} {9,9} {10,8} {11,8} {12,6}  {13}' -f $r.Id, $r.Nivel, $r.N, (N $r.Rps '0.0'), (N $r.Med '0'), (N $r.P95 '0'), (N $r.P99 '0'), (N $r.Max '0'), (N ($r.BAvg / 1KB) '0.0'), (N $r.CpuMs '0.00'), (N $r.PeakPriv '0'), (N $r.PerConn '0.0'), ($r.C0 + $r.C5 + $r.C4), $r.Desc)
}
Say ''
if ($idle -and $end) { Say ("Memoria propria: $($idle.Priv) MB no repouso inicial, $($end.Priv) MB no fim. Threads: $($idle.Thr) -> $($end.Thr).") }
$top = $Results | Sort-Object PeakPriv -Descending | Select-Object -First 5
Say 'Maiores picos de memoria:'
foreach ($r in $top) { Say ("  $($r.Id) com $($r.Nivel) simultaneos: $(N $r.PeakPriv '0') MB (+$(N $r.PerConn '0.0') MB por conexao) - $($r.Desc)") }
$slow = $Results | Where-Object { $_.Nivel -eq 1 } | Sort-Object Med -Descending | Select-Object -First 5
Say 'Paginas mais lentas sozinhas (1 por vez):'
foreach ($r in $slow) { Say ("  $($r.Id): mediana $(N $r.Med '0') ms, $(N ($r.BAvg / 1KB) '0') KB - $($r.Desc)") }
$heavy = $Results | Where-Object { $_.Nivel -eq 1 } | Sort-Object BAvg -Descending | Select-Object -First 5
Say 'Respostas mais pesadas:'
foreach ($r in $heavy) { Say ("  $($r.Id): $(N ($r.BAvg / 1KB) '0') KB em media, max $(N ($r.BMax / 1KB) '0') KB - $($r.Desc)") }
if ($Aborted) { Say 'ATENCAO: a bateria foi interrompida antes do fim (veja acima).' 'Yellow' }

} finally {
    # Apaga os arquivos temporarios (eles levam o cookie) mesmo se voce interromper com Ctrl+C.
    $wReq.Close(); $wRes.Close(); $wMem.Close()
    [IO.File]::WriteAllLines((Join-Path $OutDir 'resumo.txt'), $Resumo, $Enc)
    Remove-Item $TmpDir -Recurse -Force -ErrorAction SilentlyContinue
}
Write-Host ''
Write-Host "Pronto. Arquivos em: $OutDir" -ForegroundColor Green
Write-Host 'Mande o resumo.txt e o resultados.csv (e, se quiser, memoria.csv). O requisicoes.csv e grande e opcional.'
