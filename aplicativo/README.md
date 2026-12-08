# anaSTL

Visualizador 3D para ajustar o preenchimento local de `modelo_reparado.stl`.

## Abrir no Linux

Extraia o pacote e execute `./anaSTL/anastl` pelo terminal, ou abra `anastl`
pelo gerenciador de arquivos. Mantenha a pasta `malhas` ao lado do executável.

A barra **Raio de preenchimento** percorre nove níveis de 0,0 a 3,2 mm.
**Onde preencher** move o plano de início por toda a peça, de Z = −70
até +70 mm, em dez posições. Em −70 mm, o preenchimento atua na peça
inteira. Em +70 mm, o plano está acima da peça. A posição inicial em
28 mm reproduz o comportamento da primeira versão.
**Mostrar material adicionado** marca em laranja os pontos em que a
superfície visível avançou em relação ao original.

Use **Preenchimento** para ajustar raio e plano Z. Use **Retoques** para
escolher um pincel ou cortar uma ponta. A barra superior reúne **Navegar**,
**Enquadrar**, **Vistas**, **Desfazer** e **Salvar STL…**.

Arraste com o botão esquerdo para girar. Arraste com o botão direito,
com o botão do meio ou com **Shift** e o esquerdo para deslocar a vista.
A roda aproxima o ponto sob o cursor. Um duplo clique na peça leva
esse ponto ao centro e passa a girar em torno dele. **Enquadrar peça**
restaura a vista inicial. Durante um retoque, segure **Espaço** e arraste
para girar. Use **Esc** para voltar à navegação.

**Salvar como…** grava o STL correspondente ao raio e à altura
selecionados. O plano e o destaque são guias da visualização.

Para retocar a superfície, escolha **Suavizar** ou **Média ao redor**.
**Suavizar** reduz picos e depressões pequenas usando os vizinhos de cada
vértice. Em desníveis maiores, arraste **Média ao redor** sobre a área a
corrigir. Cada ponto do traço usa a altura e a inclinação médias da
superfície conectada em torno do pincel.

Para sulcos ou saliências bem definidos, use **Reparo local**. Selecione
**Preencher rebaixo** ou **Baixar saliência** e ajuste o raio para cobrir
o defeito com uma margem de superfície regular. Arraste, ou mantenha o
botão pressionado sobre o ponto para aplicar o reparo progressivamente.
O pincel desloca a superfície existente em direção à altura do contorno.

Para uma ponta fina que sobressai da peça, use **Cortar ponta** e dê
um clique perto da extremidade. O aplicativo procura automaticamente
a base, remove a ponta dentro do raio e fecha o contorno. Use
**Desfazer** para recuperar a malha anterior.

Ajuste o **Raio** e a **Força** no painel. Use **Alt + arraste** para
girar com o pincel ativo e **Desfazer** para remover o último traço.
**Salvar como…** inclui os retoques no STL. Desfaça ou limpe os retoques
para voltar a mudar os níveis de preenchimento.

O aplicativo usa um driver gráfico compatível com WGPU. Se X11 estiver
disponível, ele é preferido para a janela, inclusive em sessões Wayland
com XWayland. Para iniciar com Wayland nativo, execute
`ANASTL_WAYLAND=1 ./anaSTL/anastl`.
O diálogo de arquivo usa o portal do desktop ou o Zenity. O executável
e as malhas do pacote dispensam Python.

## Reproduzir o build

A preparação das malhas usa arquivos locais mantidos fora do Git.
Na raiz do projeto, disponibilize `modelo_reparado.stl` e, em
`resultados_python/`, as variantes `osso_cabeca_leve.stl` e
`osso_cabeca_forte.stl`. A grade voxelizada será gerada caso esteja ausente.

A partir da raiz do projeto, com Rust 1.95 ou superior e `uv` instalado:

```sh
uv run --python 3.13 --no-project --with-requirements requirements-reparo.txt \
  reparar_osso.py --niveis-app aplicativo/dist/anaSTL/malhas
cargo build --release --locked --manifest-path aplicativo/Cargo.toml
install -m 755 aplicativo/target/release/anastl aplicativo/dist/anaSTL/anastl
install -m 644 aplicativo/README.md aplicativo/dist/anaSTL/LEIA-ME.md
./aplicativo/dist/anaSTL/anastl
```

O relatório `malhas/verificacao.json` registra as verificações das 70 malhas
geradas. A malha de 0,0 mm e as de 1,6 e 3,2 mm em Z = 28 mm são cópias dos
STLs já aprovados.
