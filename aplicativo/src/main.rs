mod corte;
mod malhas;
mod pincel;
mod visualizacao;

use std::{
    collections::VecDeque,
    fs, io,
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{self, Receiver, Sender},
    },
    thread,
};

use eframe::{egui, egui_wgpu};
use malhas::{ALTURA_PADRAO, ALTURAS, Malha, Malhas, NIVEIS, indice_malha};
use pincel::{Acao, Edicao};
use visualizacao::{Camera, Desenho, PROFUNDIDADE, Renderizador};

const FUNDO: egui::Color32 = egui::Color32::from_rgb(20, 26, 34);
const PAINEL: egui::Color32 = egui::Color32::from_rgb(29, 37, 48);
const DESTAQUE: egui::Color32 = egui::Color32::from_rgb(138, 228, 205);
const COR_ADICIONADO: egui::Color32 = egui::Color32::from_rgb(255, 179, 84);
const ERRO: egui::Color32 = egui::Color32::from_rgb(255, 171, 155);

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let executavel = std::env::current_exe()?;
    let pasta = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| executavel.with_file_name("malhas"));
    #[cfg(target_os = "linux")]
    let event_loop_builder = (std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty())
        && std::env::var_os("ANASTL_WAYLAND").as_deref() != Some(std::ffi::OsStr::new("1")))
    .then(|| -> eframe::EventLoopBuilderHook {
        Box::new(|builder| {
            use winit::platform::x11::EventLoopBuilderExtX11 as _;
            builder.with_x11();
        })
    });
    let opcoes = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1100.0, 730.0])
            .with_min_inner_size([720.0, 650.0]),
        renderer: eframe::Renderer::Wgpu,
        depth_buffer: PROFUNDIDADE,
        #[cfg(target_os = "linux")]
        event_loop_builder,
        ..Default::default()
    };
    Ok(eframe::run_native(
        "anaSTL",
        opcoes,
        Box::new(move |cc| {
            let render = cc.wgpu_render_state.as_ref().ok_or_else(|| {
                io::Error::other("Renderização WGPU indisponível neste computador")
            })?;
            Renderizador::instalar(render);
            let mut visual = egui::Visuals::dark();
            visual.panel_fill = PAINEL;
            visual.window_fill = PAINEL;
            visual.weak_text_color = Some(egui::Color32::from_rgb(163, 177, 192));
            visual.widgets.active.bg_fill = DESTAQUE;
            visual.selection.bg_fill = egui::Color32::from_rgb(48, 114, 106);
            cc.egui_ctx.set_visuals(visual);

            let max_buffer_bytes = render.device.limits().max_buffer_size;
            let pasta_carregamento = pasta.clone();
            let (envio, carga) = mpsc::channel();
            let (pedir_malha, pedidos) = mpsc::channel();
            let (enviar_malha, novas_malhas) = mpsc::channel();
            let ctx = cc.egui_ctx.clone();
            thread::spawn(move || {
                let malhas = Malhas::carregar(&pasta_carregamento, max_buffer_bytes).map(Arc::new);
                let _ = envio.send(malhas.clone());
                ctx.request_repaint();
                if let Ok(malhas) = malhas {
                    let mut recentes = VecDeque::<Arc<Malha>>::with_capacity(3);
                    while let Ok(primeiro) = pedidos.recv() {
                        let indice = pedidos.try_iter().last().unwrap_or(primeiro);
                        let resultado = recentes
                            .iter()
                            .position(|malha| malha.indice == indice)
                            .and_then(|pos| recentes.remove(pos))
                            .map_or_else(|| malhas.ler_nivel(indice), Ok);
                        if let Ok(malha) = &resultado {
                            if recentes.len() == 3 {
                                recentes.pop_front();
                            }
                            recentes.push_back(Arc::clone(malha));
                        }
                        if enviar_malha.send((indice, resultado)).is_err() {
                            break;
                        }
                        ctx.request_repaint();
                    }
                }
            });
            Ok(Box::new(App {
                pasta,
                carga,
                pedir_malha,
                novas_malhas,
                malhas: None,
                visivel: None,
                solicitado: 0,
                erro_nivel: None,
                erro_carga: None,
                camera: Camera::default(),
                nivel: 0,
                altura: ALTURA_PADRAO,
                destacar: false,
                aba_retoque: false,
                mostrar_plano: true,
                pincel: None,
                raio_pincel: 4.0,
                forca_pincel: 0.65,
                edicao: None,
                ultimo_ponto: None,
                ultimo_reparo: None,
                preencher_reparo: true,
                revisao: 0,
                confirmar_reversao: false,
                corte_ativo: false,
                raio_corte: 8.0,
                corte_pendente: None,
                cortada: None,
                historico_cortes: Vec::new(),
                limite_gpu: max_buffer_bytes,
                confirmar: None,
                gravacao: None,
                mensagem: None,
            }))
        }),
    )?)
}

struct Exportacao {
    destino: PathBuf,
    malha: Arc<Malha>,
    retoques: Option<Arc<[malhas::Vertice]>>,
}

struct AntesDoCorte {
    cortada: Option<Arc<Malha>>,
    edicao: Option<Edicao>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ModoPincel {
    Suavizar,
    MediaAoRedor,
    Reparo,
}

struct App {
    pasta: PathBuf,
    carga: Receiver<Result<Arc<Malhas>, String>>,
    pedir_malha: Sender<usize>,
    novas_malhas: Receiver<(usize, Result<Arc<Malha>, String>)>,
    malhas: Option<Arc<Malhas>>,
    visivel: Option<Arc<Malha>>,
    solicitado: usize,
    erro_nivel: Option<String>,
    erro_carga: Option<String>,
    camera: Camera,
    nivel: usize,
    altura: usize,
    destacar: bool,
    aba_retoque: bool,
    mostrar_plano: bool,
    pincel: Option<ModoPincel>,
    raio_pincel: f32,
    forca_pincel: f32,
    edicao: Option<Edicao>,
    ultimo_ponto: Option<egui::Pos2>,
    ultimo_reparo: Option<f64>,
    preencher_reparo: bool,
    revisao: u64,
    confirmar_reversao: bool,
    corte_ativo: bool,
    raio_corte: f32,
    corte_pendente: Option<Receiver<Result<Arc<Malha>, &'static str>>>,
    cortada: Option<Arc<Malha>>,
    historico_cortes: Vec<AntesDoCorte>,
    limite_gpu: u64,
    confirmar: Option<Exportacao>,
    gravacao: Option<Receiver<Result<PathBuf, String>>>,
    mensagem: Option<(String, bool)>,
}

impl App {
    fn marcar_corte(&mut self, resposta: &egui::Response, centro: glam::Vec3, malha: &Arc<Malha>) {
        if resposta.ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.corte_ativo = false;
        }
        if !self.corte_ativo
            || self.corte_pendente.is_some()
            || !resposta.clicked_by(egui::PointerButton::Primary)
        {
            return;
        }
        let Some(cursor) = resposta.interact_pointer_pos() else {
            return;
        };
        let vertices = self
            .edicao
            .as_ref()
            .map_or(&malha.vertices, |edicao| &edicao.vertices);
        let Some((face, ponto)) = self.camera.acertar(centro, resposta.rect, cursor, vertices)
        else {
            return;
        };
        let vertices = Arc::clone(vertices);
        let malha = Arc::clone(malha);
        let raio = self.raio_corte;
        let (cima, vista) = self.camera.eixos_corte();
        let limite = self.limite_gpu;
        let (envio, retorno) = mpsc::channel();
        self.corte_pendente = Some(retorno);
        self.mensagem = None;
        let ctx = resposta.ctx.clone();
        thread::spawn(move || {
            let resultado =
                corte::corte_automatico(&malha, &vertices, ponto, face, cima, vista, raio)
                    .and_then(|cortada| {
                        if (cortada.vertices.len() * size_of::<malhas::Vertice>()) as u64 > limite {
                            Err("A malha cortada supera a capacidade de exibição.")
                        } else {
                            Ok(Arc::new(cortada))
                        }
                    });
            let _ = envio.send(resultado);
            ctx.request_repaint();
        });
    }

    fn aplicar_pincel(&mut self, resposta: &egui::Response, centro: glam::Vec3, base: &Malha) {
        let (primario, modificadores) = resposta
            .ctx
            .input(|i| (i.pointer.primary_down(), i.modifiers));
        let posicionando = base.indice == self.solicitado
            && !modificadores.shift
            && !modificadores.alt
            && primario
            && resposta.is_pointer_button_down_on();
        let cursor = resposta
            .interact_pointer_pos()
            .filter(|ponto| posicionando && resposta.rect.contains(*ponto));
        let (Some(modo), Some(cursor)) = (self.pincel, cursor) else {
            if let Some(edicao) = &mut self.edicao {
                edicao.concluir_traco();
            }
            self.ultimo_ponto = None;
            self.ultimo_reparo = None;
            return;
        };
        let alcance = self
            .camera
            .tamanho_na_tela(self.raio_pincel, resposta.rect.height());
        let espacamento = (alcance * 0.25).max(2.0);
        let anterior = self.ultimo_ponto.unwrap_or(cursor);
        let distancia = anterior.distance(cursor);
        let agora = resposta.ctx.input(|i| i.time);
        let parado = self.ultimo_ponto.is_some() && distancia < espacamento;
        if modo == ModoPincel::Reparo {
            resposta
                .ctx
                .request_repaint_after(std::time::Duration::from_millis(85));
        }
        let repetir = modo == ModoPincel::Reparo
            && self
                .ultimo_reparo
                .is_none_or(|ultimo| agora - ultimo >= 0.08);
        if parado && !repetir {
            return;
        }
        if modo == ModoPincel::Reparo {
            self.ultimo_reparo = Some(agora);
        }

        let amostras = ((distancia / espacamento).ceil() as usize).clamp(1, 5);
        let mut mudou = false;
        for i in 1..=amostras {
            let amostra = anterior.lerp(cursor, i as f32 / amostras as f32);
            let vertices = self
                .edicao
                .as_ref()
                .map_or(base.vertices.as_ref(), |edicao| &edicao.vertices);
            if let Some((face, ponto)) =
                self.camera
                    .acertar(centro, resposta.rect, amostra, vertices)
            {
                let edicao = self
                    .edicao
                    .get_or_insert_with(|| Edicao::nova(Arc::clone(&base.vertices)));
                let acao = match modo {
                    ModoPincel::Suavizar => Acao::Suavizar,
                    ModoPincel::MediaAoRedor => Acao::MediaAoRedor,
                    ModoPincel::Reparo => Acao::Reparar {
                        vista: self.camera.direcao(),
                        preencher: self.preencher_reparo,
                    },
                };
                mudou |= edicao.aplicar(face, ponto, self.raio_pincel, self.forca_pincel, acao);
            }
        }
        if mudou {
            self.revisao += 1;
        }
        self.ultimo_ponto = Some(cursor);
    }

    fn atualizar_selecao(&mut self) {
        let Some(malhas) = &self.malhas else {
            return;
        };
        let indice = indice_malha(self.altura, self.nivel);
        if self.solicitado == indice {
            return;
        }
        self.solicitado = indice;
        self.edicao = None;
        self.ultimo_ponto = None;
        self.ultimo_reparo = None;
        self.erro_nivel = None;
        if indice == 0 {
            self.visivel = Some(Arc::clone(&malhas.original));
        } else if !self
            .visivel
            .as_ref()
            .is_some_and(|malha| malha.indice == indice)
            && self.pedir_malha.send(indice).is_err()
        {
            self.erro_nivel = Some("O carregamento foi interrompido.".into());
        }
    }

    fn escolher_destino(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let Some(malha) = self
            .cortada
            .clone()
            .or_else(|| self.visivel.clone())
            .filter(|m| m.indice == self.solicitado)
        else {
            return;
        };
        let nome = format!(
            "modelo-preenchimento-{}mm-z{}mm.stl",
            raio(self.nivel).replace(',', "-"),
            ALTURAS[self.altura],
        );
        let Some(mut destino) = rfd::FileDialog::new()
            .set_parent(frame)
            .set_title("Salvar como")
            .set_file_name(nome)
            .add_filter("Modelo STL", &["stl"])
            .save_file()
        else {
            return;
        };

        if !destino
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("stl"))
        {
            destino.set_extension("stl");
        }
        let retoques = self
            .edicao
            .as_ref()
            .filter(|edicao| edicao.alterada())
            .map(|edicao| Arc::clone(&edicao.vertices));
        let exportacao = Exportacao {
            destino,
            malha,
            retoques,
        };
        match fs::symlink_metadata(&exportacao.destino) {
            Ok(_) => self.confirmar = Some(exportacao),
            Err(erro) if erro.kind() == io::ErrorKind::NotFound => {
                self.salvar(exportacao, false, ctx)
            }
            Err(erro) => {
                self.mensagem = Some((format!("Não foi possível acessar o destino: {erro}"), true))
            }
        }
    }

    fn salvar(&mut self, exportacao: Exportacao, substituir: bool, ctx: &egui::Context) {
        let pasta = self.pasta.clone();
        let ctx = ctx.clone();
        let (envio, retorno) = mpsc::channel();
        self.gravacao = Some(retorno);
        self.mensagem = None;
        thread::spawn(move || {
            let atualizado = exportacao.retoques.as_ref().map(|vertices| {
                pincel::stl_revisado(&exportacao.malha.stl, &exportacao.malha.vertices, vertices)
            });
            let resultado = malhas::exportar(
                atualizado.as_deref().unwrap_or(&exportacao.malha.stl),
                &exportacao.destino,
                substituir,
                &pasta,
            )
            .map_err(|erro| {
                format!(
                    "Não foi possível salvar em {}: {erro}",
                    exportacao.destino.display()
                )
            })
            .map(|()| exportacao.destino);
            let _ = envio.send(resultado);
            ctx.request_repaint();
        });
    }

    fn desfazer(&mut self) {
        if self.edicao.as_mut().is_some_and(Edicao::desfazer) {
            self.revisao += 1;
        } else if let Some(antes) = self.historico_cortes.pop() {
            self.cortada = antes.cortada;
            self.edicao = antes.edicao;
            self.revisao += 1;
        }
    }

    fn tem_retoques(&self) -> bool {
        self.cortada.is_some() || self.edicao.as_ref().is_some_and(Edicao::alterada)
    }

    fn barra(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) {
        let pronto = self
            .visivel
            .as_ref()
            .is_some_and(|m| m.indice == self.solicitado);
        let ocupado = self.corte_pendente.is_some();
        let salvar = pronto && !ocupado && self.gravacao.is_none();
        let desfazer = self.tem_retoques() && !ocupado;
        let ctx = ui.ctx().clone();
        let (tecla_salvar, tecla_desfazer, enquadrar, escapar) = if ctx.egui_wants_keyboard_input()
        {
            (false, false, false, false)
        } else {
            ctx.input_mut(|i| {
                (
                    i.consume_key(egui::Modifiers::CTRL, egui::Key::S),
                    i.consume_key(egui::Modifiers::CTRL, egui::Key::Z),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Home),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
                )
            })
        };
        if escapar {
            self.pincel = None;
            self.corte_ativo = false;
        }
        ui.horizontal_wrapped(|ui| {
            ui.strong("anaSTL");
            ui.separator();
            if ui
                .selectable_label(self.pincel.is_none() && !self.corte_ativo, "Navegar")
                .clicked()
            {
                self.pincel = None;
                self.corte_ativo = false;
            }
            if ui.button("Enquadrar").on_hover_text("Home").clicked() || enquadrar {
                self.camera = Camera::default();
            }
            ui.menu_button("Vistas", |ui| {
                for (nome, azimute, elevacao) in [
                    ("Frente", -std::f32::consts::FRAC_PI_2, 0.0),
                    ("Lado", 0.0, 0.0),
                    ("Topo", -std::f32::consts::FRAC_PI_2, 1.55),
                ] {
                    if ui.button(nome).clicked() {
                        self.camera.orientar(azimute, elevacao);
                        ui.close();
                    }
                }
            });
            ui.separator();
            if (ui
                .add_enabled(desfazer, egui::Button::new("Desfazer"))
                .on_hover_text("Ctrl+Z")
                .clicked()
                || tecla_desfazer)
                && desfazer
            {
                self.desfazer();
            }
            if (ui
                .add_enabled(
                    salvar,
                    egui::Button::new(egui::RichText::new("Salvar STL…").color(FUNDO).strong())
                        .fill(DESTAQUE),
                )
                .on_hover_text("Ctrl+S")
                .clicked()
                || tecla_salvar)
                && salvar
            {
                self.escolher_destino(&ctx, frame);
            }
        });
        if let Some((mensagem, erro)) = &self.mensagem {
            ui.colored_label(if *erro { ERRO } else { DESTAQUE }, mensagem);
        } else if ocupado {
            ui.weak("Cortando a ponta…");
        } else if self.gravacao.is_some() {
            ui.weak("Salvando STL…");
        } else if self.pincel.is_some() || self.corte_ativo {
            ui.weak(
                "Segure Espaço e arraste para girar · Botão direito para mover · Esc para sair",
            );
        } else {
            ui.weak("Arraste para girar · Botão direito para mover · Roda para aproximar · Duplo clique para focar");
        }
    }

    fn controles(&mut self, ui: &mut egui::Ui) {
        let editada = self.tem_retoques();
        let corte_em_andamento = self.corte_pendente.is_some();
        let nivel_pronto = self
            .visivel
            .as_ref()
            .is_some_and(|m| m.indice == self.solicitado);
        ui.horizontal(|ui| {
            if ui
                .selectable_label(!self.aba_retoque, "Preenchimento")
                .clicked()
            {
                self.aba_retoque = false;
                self.pincel = None;
                self.corte_ativo = false;
            }
            if ui.selectable_label(self.aba_retoque, "Retoques").clicked() {
                self.aba_retoque = true;
            }
        });
        ui.separator();
        if self.aba_retoque {
            ui.label(egui::RichText::new("Pincéis").strong());
            ui.add_enabled_ui(nivel_pronto && !corte_em_andamento, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (modo, nome) in [
                        (ModoPincel::Suavizar, "Suavizar"),
                        (ModoPincel::MediaAoRedor, "Média ao redor"),
                        (ModoPincel::Reparo, "Reparo local"),
                    ] {
                        let selecionado = self.pincel == Some(modo);
                        if ui.selectable_label(selecionado, nome).clicked() {
                            self.pincel = (!selecionado).then_some(modo);
                            self.corte_ativo = false;
                        }
                    }
                    if ui
                        .selectable_label(self.corte_ativo, "Cortar ponta")
                        .clicked()
                    {
                        self.corte_ativo = !self.corte_ativo;
                        self.pincel = None;
                        self.mensagem = None;
                    }
                });
            });
            if self.pincel == Some(ModoPincel::Reparo) {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.preencher_reparo, true, "Preencher rebaixo");
                    ui.selectable_value(&mut self.preencher_reparo, false, "Baixar saliência");
                });
            }
            if self.pincel.is_some() || self.corte_ativo {
                ui.horizontal(|ui| {
                    ui.label("Raio");
                    let raio = if self.corte_ativo {
                        &mut self.raio_corte
                    } else {
                        &mut self.raio_pincel
                    };
                    ui.add(
                        egui::DragValue::new(raio)
                            .range(0.5..=18.0)
                            .speed(0.1)
                            .fixed_decimals(1)
                            .suffix(" mm"),
                    );
                    if self.pincel.is_some() {
                        ui.label("Força");
                        ui.add(
                            egui::DragValue::new(&mut self.forca_pincel)
                                .range(0.1..=1.0)
                                .speed(0.01)
                                .fixed_decimals(2),
                        );
                    }
                });
            }
            if self.corte_ativo {
                ui.label("Clique na ponta que quer remover.");
            } else if self.pincel.is_some() {
                ui.label("Arraste sobre a área que quer retocar.");
            }
        } else {
            ui.label(egui::RichText::new("Raio de preenchimento").strong());
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!("{} mm", raio(self.nivel)))
                        .size(29.0)
                        .color(DESTAQUE)
                        .strong(),
                );
                if let Some(descricao) = match self.nivel {
                    0 => Some("Antes"),
                    4 => Some("Leve"),
                    8 => Some("Forte"),
                    _ => None,
                } {
                    ui.label(descricao);
                }
            });
            ui.spacing_mut().slider_width = ui.available_width();
            ui.add_enabled(
                self.malhas.is_some() && !editada && !corte_em_andamento,
                egui::Slider::new(&mut self.nivel, 0..=NIVEIS - 1)
                    .show_value(false)
                    .trailing_fill(true),
            );
            ui.horizontal(|ui| {
                ui.weak("0,0 mm");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.weak("3,2 mm");
                });
            });
            ui.add_space(15.0);
            ui.label(egui::RichText::new("Onde preencher").strong());
            ui.label(
                egui::RichText::new(format!("A partir de Z = {} mm", ALTURAS[self.altura]))
                    .color(DESTAQUE),
            );
            ui.add_enabled(
                self.malhas.is_some() && !editada && !corte_em_andamento,
                egui::Slider::new(&mut self.altura, 0..=ALTURAS.len() - 1)
                    .show_value(false)
                    .trailing_fill(true),
            )
            .on_hover_text_at_pointer("Desloque o plano que marca o início do preenchimento");
            ui.horizontal(|ui| {
                ui.weak("−70 mm");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.weak("+70 mm");
                });
            });
            if self.altura == 0 {
                ui.weak("Peça inteira");
            } else if self.altura == ALTURAS.len() - 1 {
                ui.weak("Acima da peça · sem preenchimento");
            }
            self.atualizar_selecao();
            ui.add_space(10.0);
            ui.add_enabled(
                self.malhas.is_some(),
                egui::Checkbox::new(
                    &mut self.destacar,
                    egui::RichText::new("Mostrar material adicionado").color(COR_ADICIONADO),
                ),
            );
            ui.add_space(12.0);
            ui.checkbox(&mut self.mostrar_plano, "Mostrar plano Z");
            if editada {
                ui.weak("Os ajustes de preenchimento ficam bloqueados enquanto houver retoques.");
            }
        }
        if self.aba_retoque
            && editada
            && ui
                .add_enabled(!corte_em_andamento, egui::Button::new("Limpar retoques…"))
                .clicked()
        {
            self.confirmar_reversao = true;
        }
        if let Some(erro) = &self.erro_nivel {
            ui.colored_label(ERRO, erro);
        } else if self.malhas.is_some() && !nivel_pronto {
            ui.weak("Carregando o nível selecionado…");
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, _ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.malhas.is_none() && self.erro_carga.is_none() {
            match self.carga.try_recv() {
                Ok(Ok(malhas)) => {
                    self.visivel = Some(Arc::clone(&malhas.original));
                    self.malhas = Some(malhas);
                }
                Ok(Err(erro)) => self.erro_carga = Some(erro),
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.erro_carga = Some("O carregamento foi interrompido.".into())
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        for (indice, resultado) in self.novas_malhas.try_iter() {
            if indice == self.solicitado {
                match resultado {
                    Ok(malha) => self.visivel = Some(malha),
                    Err(erro) => self.erro_nivel = Some(erro),
                }
            }
        }
        if let Some(retorno) = &self.corte_pendente {
            match retorno.try_recv() {
                Ok(Ok(malha)) => {
                    self.historico_cortes.push(AntesDoCorte {
                        cortada: self.cortada.replace(malha),
                        edicao: self.edicao.take(),
                    });
                    self.revisao += 1;
                    self.corte_pendente = None;
                    self.mensagem = Some(("Ponta removida.".into(), false));
                }
                Ok(Err(erro)) => {
                    self.mensagem = Some((erro.into(), true));
                    self.corte_pendente = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.mensagem = Some(("O corte foi interrompido.".into(), true));
                    self.corte_pendente = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(retorno) = &self.gravacao {
            self.mensagem = Some(match retorno.try_recv() {
                Ok(Ok(path)) => (format!("STL salvo em {}", path.display()), false),
                Ok(Err(erro)) => (erro, true),
                Err(mpsc::TryRecvError::Disconnected) => {
                    ("A gravação foi interrompida.".into(), true)
                }
                Err(mpsc::TryRecvError::Empty) => return,
            });
            self.gravacao = None;
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        egui::Panel::top("comandos")
            .frame(egui::Frame::new().fill(PAINEL).inner_margin(10))
            .show(ui, |ui| self.barra(ui, frame));
        egui::Panel::left("preenchimento")
            .exact_size(285.0)
            .resizable(false)
            .frame(egui::Frame::new().fill(PAINEL).inner_margin(22))
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| self.controles(ui));
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(FUNDO))
            .show(ui, |ui| {
                if let (Some(malhas), Some(visivel)) = (self.malhas.clone(), self.visivel.clone()) {
                    let visivel = self.cortada.clone().unwrap_or(visivel);
                    let (area, resposta) =
                        ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
                    let vertices = self
                        .edicao
                        .as_ref()
                        .map_or(visivel.vertices.as_ref(), |edicao| &edicao.vertices);
                    let navegar = resposta.ctx.input(|i| i.key_down(egui::Key::Space));
                    self.camera.interagir(
                        &resposta,
                        malhas.centro,
                        vertices,
                        (self.pincel.is_some() || self.corte_ativo) && !navegar,
                    );
                    if navegar {
                        if let Some(edicao) = self.edicao.as_mut() {
                            edicao.concluir_traco();
                        }
                        self.ultimo_ponto = None;
                        self.ultimo_reparo = None;
                    } else if self.corte_ativo {
                        self.marcar_corte(&resposta, malhas.centro, &visivel);
                    } else if self.corte_pendente.is_none() {
                        self.aplicar_pincel(&resposta, malhas.centro, &visivel);
                    }
                    let matriz = self
                        .camera
                        .matriz(malhas.centro, area.width() / area.height().max(1.0));
                    let desenho = Desenho::novo(
                        &visivel,
                        matriz,
                        area,
                        malhas
                            .capacidade_vertices
                            .max((visivel.vertices.len() * size_of::<malhas::Vertice>()) as u64),
                        (self.destacar
                            && (visivel.indice != 0
                                || self.edicao.as_ref().is_some_and(Edicao::alterada)))
                        .then_some(malhas.original.as_ref()),
                    );
                    let desenho =
                        if let Some(edicao) = self.edicao.as_ref().filter(|e| e.alterada()) {
                            desenho.com_retoques(Arc::clone(&edicao.vertices), self.revisao)
                        } else if self.cortada.is_some() {
                            desenho.com_retoques(Arc::clone(&visivel.vertices), self.revisao)
                        } else {
                            desenho
                        };
                    ui.painter()
                        .add(egui_wgpu::Callback::new_paint_callback(area, desenho));
                    if self.mostrar_plano && !self.aba_retoque {
                        visualizacao::desenhar_plano(
                            ui.painter(),
                            area,
                            matriz,
                            malhas.centro,
                            malhas.meia_extensao_plano,
                            ALTURAS[self.altura] as f32,
                        );
                    }
                    if !navegar
                        && self.pincel.is_some()
                        && let Some(cursor) = resposta.hover_pos()
                    {
                        ui.painter().with_clip_rect(area).circle_stroke(
                            cursor,
                            self.camera.tamanho_na_tela(self.raio_pincel, area.height()),
                            egui::Stroke::new(1.5, DESTAQUE),
                        );
                    }
                } else {
                    ui.centered_and_justified(|ui| {
                        if let Some(erro) = &self.erro_carga {
                            ui.colored_label(ERRO, format!("Falha ao carregar a malha\n{erro}"));
                        } else {
                            ui.label("Carregando os níveis de preenchimento…");
                        }
                    });
                }
            });

        if self.confirmar_reversao {
            let modal =
                egui::Modal::new(egui::Id::unique("limpar_retoques")).show(ui.ctx(), |ui| {
                    ui.heading("Limpar os retoques?");
                    ui.horizontal(|ui| {
                        (
                            ui.button("Cancelar").clicked(),
                            ui.button("Limpar retoques").clicked(),
                        )
                    })
                    .inner
                });
            let (cancelar, limpar) = modal.inner;
            if limpar {
                self.edicao = None;
                self.cortada = None;
                self.historico_cortes.clear();
                self.ultimo_ponto = None;
                self.ultimo_reparo = None;
            }
            if limpar || cancelar || modal.should_close() {
                self.confirmar_reversao = false;
            }
        }

        if let Some(exportacao) = &self.confirmar {
            let modal = egui::Modal::new(egui::Id::unique("substituir")).show(ui.ctx(), |ui| {
                ui.heading("Substituir arquivo?");
                ui.label(
                    exportacao
                        .destino
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy(),
                );
                ui.horizontal(|ui| {
                    let cancelar = ui.button("Cancelar").clicked();
                    let substituir = ui.button("Substituir").clicked();
                    (cancelar, substituir)
                })
                .inner
            });
            let (cancelar, substituir) = modal.inner;
            if substituir {
                if let Some(exportacao) = self.confirmar.take() {
                    self.salvar(exportacao, true, ui.ctx());
                }
            } else if cancelar || modal.should_close() {
                self.confirmar = None;
            }
        }
    }
}

fn raio(nivel: usize) -> String {
    let decimos = nivel * 4;
    format!("{},{}", decimos / 10, decimos % 10)
}
