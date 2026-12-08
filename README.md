# anaSTL

Aplicativo desktop em Rust para inspecionar, preencher e retocar uma malha STL em 3D. O projeto foi desenvolvido para a peça `modelo_reparado.stl` e usa WGPU para renderizar a visualização.

## Como usar

1. Em **Preenchimento**, ajuste o raio de **0,0 a 3,2 mm** e a altura inicial de **Z = −70 a +70 mm**. Ative **Mostrar material adicionado** para comparar a superfície visível com a malha original.
2. Em **Retoques**, use **Suavizar** para irregularidades finas, **Média ao redor** para desníveis, **Reparo local** para rebaixos e saliências ou **Cortar ponta** para remover uma ponta fina com um clique.
3. Use **Salvar STL…** para exportar o nível exibido com os retoques aplicados. **Desfazer** restaura a edição anterior.

Arraste com o botão esquerdo para girar e com o direito ou do meio para deslocar a vista. Use a roda para aproximar o ponto sob o cursor e dê um duplo clique na peça para mudar o foco. Durante um retoque, segure **Espaço** e arraste para girar. Use **Home** para reenquadrar, **Ctrl+Z** para desfazer e **Ctrl+S** para abrir o diálogo de exportação.

## Compilar e executar no Linux

Requer Rust 1.95 ou superior, um driver gráfico compatível com WGPU e, para o diálogo de exportação, o portal do desktop ou o Zenity. A preparação das malhas requer Python 3.13 e `uv`.

Os modelos STL ficam fora do Git. Disponibilize `modelo_reparado.stl` na raiz e `osso_cabeca_leve.stl` e `osso_cabeca_forte.stl` em `resultados_python/`. O script `reparar_osso.py`, executado sem argumentos, também pode gerar as duas variantes de referência a partir do modelo local.

```sh
uv run --python 3.13 --no-project --with-requirements requirements-reparo.txt \
  reparar_osso.py --niveis-app aplicativo/dist/anaSTL/malhas

cargo build --release --locked --manifest-path aplicativo/Cargo.toml
install -m 755 aplicativo/target/release/anastl aplicativo/dist/anaSTL/anastl
./aplicativo/dist/anaSTL/anastl
```

Mantenha `malhas/` ao lado do executável. Com as malhas já preparadas, o aplicativo roda sem Python. Consulte o [guia do aplicativo](aplicativo/README.md) para mais detalhes sobre os controles e o suporte a X11 e Wayland.

## Executar com Docker

Em um desktop Linux com X11 ou XWayland, prepare as malhas com o comando acima ou use a pasta `malhas/` de um pacote já extraído. O Dockerfile compila o app e inclui o Zenity para o diálogo de exportação. A imagem usa renderização por software com Mesa quando executada sem acesso à GPU.

Na raiz do repositório, com `DISPLAY` definido e um arquivo de autenticação X11 acessível pelo seu usuário, execute:

```sh
docker build -t anastl .
mkdir -p saida-stl
docker run --rm \
  --user "$(id -u):$(id -g)" \
  --env DISPLAY --env XAUTHORITY=/tmp/anastl.xauth \
  --mount "type=bind,src=${XAUTHORITY:-$HOME/.Xauthority},dst=/tmp/anastl.xauth,readonly" \
  --mount "type=bind,src=/tmp/.X11-unix,dst=/tmp/.X11-unix,readonly" \
  --mount "type=bind,src=$PWD/aplicativo/dist/anaSTL/malhas,dst=/opt/anastl/malhas,readonly" \
  --mount "type=bind,src=$PWD/saida-stl,dst=/saida" \
  anastl
```

Se as malhas estiverem em outra pasta, ajuste o caminho de origem dessa montagem. No diálogo **Salvar STL…**, escolha `/saida` para gravar em `saida-stl/` no computador.

## Como funciona

- [Aplicativo Rust](aplicativo/) usa eframe e WGPU para a interface, câmera e visualização. Carrega a variante selecionada em segundo plano.
- [Preparação de malhas](reparar_osso.py) usa uma grade de 0,4 mm para o fechamento volumétrico e salva as variantes em STL. O relatório registra fechamento, orientação e preservação da região abaixo do corte.
- [Comparação visual](comparar_reparo.py) gera uma imagem das variantes de referência com câmera e iluminação fixas.

O fluxo usa a peça de referência e suas variantes pré-calculadas. O preenchimento é uma aproximação geométrica e não certifica fidelidade anatômica nem aptidão para impressão.

## Testes

```sh
cargo test --release --locked --manifest-path aplicativo/Cargo.toml
```
