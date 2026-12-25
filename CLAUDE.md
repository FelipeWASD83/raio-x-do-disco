# CLAUDE.md: raio-x-do-disco

App de janela em Rust (egui) para Windows que lê um disco inteiro e mostra o que ocupa espaço, no estilo do
TreeSize, do WizTree e do SpaceSniffer. Em português ou inglês, conforme o idioma do Windows. A versão mora no
`Cargo.toml` e no topo do `CHANGELOG.md` (andam juntos). Repositório público (MIT). Até a 2.0.0 era em Python
com tkinter; esse código está no histórico do git.

## Comandos

```powershell
cargo build --release                                            # target\release\raio-x-do-disco.exe
cargo test                                                       # tudo, sem abrir janela
cargo run --release --example dump -- C:\Windows                 # leitura sem janela, imprime os totais
cargo run --release --example photos -- <pasta> [raiz de verdade]  # fotos da janela, desenhadas fora da tela
powershell -ExecutionPolicy Bypass -File tools\install.ps1       # instala para o usuário e cria o atalho
powershell -ExecutionPolicy Bypass -File tools\publicar-versao.ps1   # publica a release (só o dono decide)
```

O instalado fica em `%LOCALAPPDATA%\Programs\Raio-X do Disco`. Argumentos do programa: `--scan C:` (já começa
lendo) e, de uso interno, `--version` (responde pelo código de saída, `3.0.0` = 30000), `--after-update` e
`--watch-update <pid>`.

## Onde está cada coisa

- `src/scan.rs`: a leitura. Cada pasta sai de `GetFileInformationByHandleEx(FileIdBothDirectoryInfo)`, que
  devolve de uma vez, para vários itens, tamanho, **espaço alocado**, atributos, etiqueta de reparse e FileId,
  sem abrir arquivo por arquivo. Sistema de arquivos que recusa a chamada cai na listagem comum.
- `src/tree.rs`: a árvore em memória e a soma. Link físico (FileId repetido) conta uma vez só, na ordem da
  árvore, e tudo fica ordenado do maior para o menor.
- `src/treemap.rs`: o mapa. Treemap "squarified" calculado nível por nível, para o limite cortar o fundo e não
  as pastas do topo. Item menor que 14×14, além do 250º da pasta ou depois de 6000 blocos vira "N itens menores".
- `src/ui/`: a janela. `mod.rs` é o app, `map.rs` desenha o mapa, `table.rs` é a tabela própria (a do
  egui_extras congela a coluna que sobra quando a janela cresce).
- `src/update.rs`: atualização pelas releases do GitHub.
- `src/disks.rs`, `fmt.rs`, `i18n.rs`, `theme.rs`: discos do Windows, números, idioma e cores.

## Decisões que não se desfazem sem motivo

- **Não segue junção nem link simbólico** (etiquetas `0xA0000003` e `0xA000000C`), mas entra nas outras pastas
  com reparse (OneDrive e afins), senão elas sumiriam da soma.
- **"Em disco" é o AllocationSize**, não o tamanho: é o que libera espaço. O laranja da raiz é
  `usado no disco - soma em disco` (MFT, diário do NTFS, pontos de restauração, pastas sem acesso).
- **Só lê.** Apagar, mover ou abrir no Explorador não existem de propósito.
- **Como administrador** liga o `SeBackupPrivilege`, que deixa listar qualquer pasta.
- **No mapa, o tamanho aparece inteiro ou não aparece.** Cortado no meio, viraria outro número.
- **O atualizador só aceita pacote com o SHA-256 que o GitHub informa**, roda a versão nova com `--version`
  antes de trocar e deixa a antiga vigiando: se a nova morrer ou não mostrar a janela em 90 s, a antiga volta.
  Rodando de dentro de `target\` ele se recusa (ali é git). O pacote da release leva só o `.exe` e a licença,
  e o nome do `.exe` não pode mudar.
- **O programa leva o runtime do C dentro** (`.cargo/config.toml`), para abrir em Windows sem o pacote do
  Visual C++.
- 12 threads: com 4 é mais lento, acima de 12 não ganha nada (medido em NVMe).

## Testes

`tests/scan.rs` lê uma pasta temporária com link físico, junção e nomes com acento e em japonês.
`tests/treemap.rs` confere a geometria. `tests/window.rs` clica e digita na janela de verdade, sem abrir nada
na tela, com um disco inventado (`tests/common`). Dois testes do `src/update.rs` ficam de fora do comum e se
pedem com `--ignored`: a troca de versão de verdade (abre janelas) e o pacote publicado no GitHub.

## Medido (25/12/2026, sem administrador)

- `C:` com 3,2 milhões de arquivos em 507 mil pastas, um depois do outro e com o PC ocupado: 22 e 18 s, contra
  42 s da versão em Python. Com o PC mais livre, até 11,5 s.
- Soma pasta por pasta igual à da versão em Python, zero diferença em três raízes (a maior, `C:\Windows`, com
  79.706 pastas e muito link físico).
- O mapa desse `C:` em 3440×1400 tem 1907 blocos: 84 ms no primeiro quadro, 2,1 ms de CPU nos seguintes.
- A janela abre em 0,3 s; na atualização que falha, a versão antiga volta em cerca de 2 s.

Não testado: o caminho como administrador, que depende da confirmação do Windows.

