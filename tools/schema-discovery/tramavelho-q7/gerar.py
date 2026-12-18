# SPDX-License-Identifier: GPL-3.0-or-later
"""Generate the Tramavelho Q7 benchmark in the current working directory."""
import json
import random
from datetime import date, timedelta
from pathlib import Path
from collections import Counter

SEED = 813479
r = random.Random(SEED)
pick = r.choice
db = {}
meta = {}
edges = []

def table(name, fields, key, role):
    spec = {}
    for pair in fields.split():
        col, width = pair.split(':')
        spec[col] = 'int' if width == 'i' else f'varchar({width})'
    db[name] = []
    meta[name] = dict(entidade=role, chave=key.split(), colunas=spec)
    return db[name]

def ids(n, base):
    return r.sample(range(base, base+8*n), n)

def fmt(day):
    return day.strftime(pick(['%Y-%m-%d', '%d/%m/%Y']))

def optional(x):
    return pick(['', None]) if r.random()<0.065 else x

def isbn(i):
    s = f'97885{72000+i//100:05d}{i%100:02d}'
    s += str(-sum(int(c)*(1 if j%2==0 else 3) for j,c in enumerate(s))%10)
    return '-'.join([s[:3],s[3:5],s[5:10],s[10:12],s[12:]]) if r.randrange(2) else s

def person():
    a = pick('Mira Iva Nilo Davi Nina Caio Lia Mara Noé Zélia Luan Célia Iris Raul Eva Artur Cora Gil Ana Bento'.split())
    b = pick('Solan Virel Névia Dalmir Tália Arvel Liné Orvina Cedri Lumé'.split())
    c = pick('Marvila Luarte Doural Vensim Neroma Silvaz Folimar Belmonte Arande Cedral Solmar Tintal'.split())
    return f'{a} {b} {c}'

pub = table('brm_house','sln:48 kx:10 polo:24','kx','editoras')
authors = table('fio_ink','pno:i rub:64 era:i','pno','autores')
topics = table('eco_bin','tagx:40 tr:i','tr','assuntos')
books = table('prm_leaf','frt:100 slot:i vint:i e13:20 nx:i selo:10','nx','títulos')
ba = table('two_risco','obrax:i vez:i hand:i','obrax hand','autoria')
bt = table('trc_mesh','seed:i vlm:i','vlm seed','indexação por assunto')
copies = table('pec_run','rid:i fita:20 raiz:i locx:16 in_d:10','rid','exemplares')
people = table('vez_peer','rot:64 mbox:75 sig:20 pulse:i since_d:10','pulse','leitores')
loans = table('giro_log','who_x:i sai:10 numx:i due_d:10 rtv:10 unitx:i','numx','empréstimos')

P = [f'V{n:04X}Q' for n in ids(40,300)]
A,T,B,C,U,L = [ids(n,b) for n,b in [(250,4000),(60,200),(600,10000),(1200,30000),(500,60000),(2400,80000)]]
for i,k in enumerate(P):
    name = ['Oficina','Edições','Casa','Selo','Ateliê'][i%5]+' '+['do Cedro','das Nuvens','da Várzea','das Dunas','do Pião','da Neblina','do Estuário','da Amora'][i//5]
    pub.append([name,k,optional(pick(['Porto Nimbo','Vila Sopro','Lago Maré','Campo Doural']))])
for k in A:
    authors.append([k,person(),pick([None,r.randint(1900,1985)])])
for i,k in enumerate(T):
    topics.append([['História','Cultura','Ecologia','Literatura','Memória','Economia','Política','Geografia','Música','Arte'][i%10],k])
    topics[-1][0]+=' '+['urbana','rural','regional','brasileira','contemporânea','comparada'][i//10]

slots = ids(588, 200000)
slots.extend(r.sample(slots,12))
r.shuffle(slots)
starts = ['Cartas','O livro','O último mapa','Travessias','A história','Vozes','Canções','O segredo','A memória','Caderno','Fábulas','Estudos','O jardim','Retratos','Atlas','Crônicas','As cores','O silêncio','Caminhos','As margens']
ends = ['do rio','das ilhas','da noite','do sertão','da praça','da lua','das águas','da mata','do porto','do inverno','das estrelas','do farol',"da caixa d'água",'do vento','da serra','do vale','da cidade','dos pássaros','das raízes','da ponte','do tempo','da chuva','do horizonte','da vila','das janelas','das marés','da colina','do mar','dos sonhos','das pedras','do quintal','da estação']
titles = r.sample([x+' '+y for x in starts for y in ends],570)
titles += r.sample(titles,30)
r.shuffle(titles)
for i,k in enumerate(B):
    books.append([titles[i],slots[i],r.randint(1965,2019),optional(isbn(i)),k,pick(P)])
    for j,a in enumerate(r.sample(A,1+i%2),1):
        ba.append([k,j,a])
    for t in r.sample(T,1+i%3):
        bt.append([t,k])
for i,k in enumerate(C):
    copies.append([k,f'09{(k*137)%100000000:08d}',B[i] if i<600 else pick(B),optional(f'{pick("ABCD")}-{r.randint(1,55):02d}'),fmt(date(2020,1,1)+timedelta(days=r.randrange(365)))])
for k in U:
    people.append([person(),optional(f'p{k*17}@tramavelho.invalid'),optional(f'FIC-Q7-{k*31:07d}'),k,fmt(date(2021,1,1)+timedelta(days=r.randrange(365)))])
# Separate windows prevent overlapping loans of the same copy.
for i,k in enumerate(L):
    if i%200==0:
        batch=r.sample(C,200)
    start=date(2022,1,1)+timedelta(days=60*(i//200)+r.randrange(28))
    ret=fmt(start+timedelta(days=r.randint(1,30))) if i<2200 or r.random()<0.55 else pick([None,''])
    loans.append([pick(U),fmt(start),k,fmt(start+timedelta(days=14)),ret,batch[i%200]])

def edge(src, col, target, dst, missing):
    rows=db[src]
    j=list(meta[src]['colunas']).index(col)
    h=list(meta[target]['colunas']).index(dst)
    domain={row[h] for row in db[target]}
    assert all(row[j] in domain for row in rows)
    for n,row in enumerate(r.sample(rows,len(rows)//50)):
        row[j]=missing+n if isinstance(missing,int) else f'V{n+61000:04X}Q'
    count=sum(row[j] not in domain for row in rows)
    assert count==len(rows)//50 and max(Counter(row[j] for row in rows).values())>1
    edges.append(dict(origem=dict(tabela=src,coluna=col),destino=dict(tabela=target,coluna=dst),cardinalidade='N:1',orfas=count))

edge('prm_leaf','selo','brm_house','kx','text')
edge('two_risco','obrax','prm_leaf','nx',16500)
edge('two_risco','hand','fio_ink','pno',6800)
edge('trc_mesh','vlm','prm_leaf','nx',16700)
edge('trc_mesh','seed','eco_bin','tr',790)
edge('pec_run','raiz','prm_leaf','nx',16900)
edge('giro_log','who_x','vez_peer','pulse',66500)
edge('giro_log','unitx','pec_run','rid',41000)

def literal(v):
    if v is None: return 'NULL'
    if isinstance(v,int): return str(v)
    return "'"+v.replace("'","''")+"'"

out=['-- MySQL dump 10.13  Distrib 8.0.36, for Linux (x86_64)',
     '-- Host: localhost    Database: tramavelho_q7',
     '/*!40101 SET @OLD_CHARACTER_SET_CLIENT=@@CHARACTER_SET_CLIENT */;',
     '/*!40101 SET @OLD_CHARACTER_SET_RESULTS=@@CHARACTER_SET_RESULTS */;',
     '/*!40101 SET @OLD_COLLATION_CONNECTION=@@COLLATION_CONNECTION */;',
     '/*!40101 SET NAMES utf8mb4 */;']
for name,rows in db.items():
    r.shuffle(rows)
    m=meta[name]
    m['linhas']=len(rows)
    cols=m['colunas']
    indices=[list(cols).index(c) for c in m['chave']]
    assert len({tuple(row[i] for i in indices) for row in rows})==len(rows)
    out.extend(['',f'-- Table structure for table `{name}`',f'DROP TABLE IF EXISTS `{name}`;',f'CREATE TABLE `{name}` ('])
    out.append(',\n'.join(f'  `{c}` {tp} DEFAULT NULL' for c,tp in cols.items()))
    out.extend([') ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;',f'-- Dumping data for table `{name}`'])
    for chunk in range(0,len(rows),200):
        out.append(f'INSERT INTO `{name}` VALUES')
        out.append(',\n'.join('('+','.join(map(literal,row))+')' for row in rows[chunk:chunk+200])+';')
for v in ['CHARACTER_SET_CLIENT','CHARACTER_SET_RESULTS','COLLATION_CONNECTION']:
    out.append(f'/*!40101 SET {v}=@OLD_{v} */;')
sql='\n'.join(out)+'\n'
answer=dict(sistema='Tramavelho Q7',semente=SEED,tabelas=meta,relacoes=edges,
    muitos_para_muitos=[dict(origem='prm_leaf',destino=t,ligacao=b,cardinalidade='N:N') for t,b in [('fio_ink','two_risco'),('eco_bin','trc_mesh')]],
    campos={k:dict(tabela=t,coluna=c) for k,t,c in [
        ('titulo','prm_leaf','frt'),('autor','fio_ink','rub'),('isbn','prm_leaf','e13'),
        ('codigo_barras_exemplar','pec_run','fita'),('nome_leitor','vez_peer','rot')]},
    alternativas=[dict(tabela='pec_run',colunas=['fita'])],
    distrator=dict(tabela='prm_leaf',coluna='slot',distintos=len(set(slots)),linhas=len(slots)),
    total_linhas=sum(map(len,db.values())),total_referencias=sum(len(db[e['origem']['tabela']]) for e in edges),
    total_orfas=sum(e['orfas'] for e in edges))
Path('dump.sql').write_bytes(sql.encode())
Path('gabarito.json').write_bytes((json.dumps(answer,ensure_ascii=False,indent=2)+'\n').encode())
