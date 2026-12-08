use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use glam::Vec3;

use crate::malhas::Vertice;

type Posicoes = HashMap<usize, Vec3>;

struct MediaLocal {
    ponto: Vec3,
    normal: Vec3,
}

#[derive(Clone, Copy)]
pub enum Acao {
    Suavizar,
    MediaAoRedor,
    Reparar { vista: Vec3, preencher: bool },
}

pub struct Edicao {
    pub vertices: Arc<[Vertice]>,
    posicoes: Vec<Vec3>,
    normais: Vec<Vec3>,
    faces: Vec<[usize; 3]>,
    incidentes: Vec<Vec<usize>>,
    traco: Posicoes,
    historico: Vec<Posicoes>,
}

impl Edicao {
    pub fn nova(vertices: Arc<[Vertice]>) -> Self {
        let mut posicoes = Vec::new();
        let mut ids = HashMap::new();
        let (triangulos, _) = vertices.as_chunks::<3>();
        let faces: Vec<_> = triangulos
            .iter()
            .map(|face| {
                face.map(|vertice| {
                    let chave = vertice
                        .posicao
                        .map(|v| if v == 0.0 { 0 } else { v.to_bits() });
                    *ids.entry(chave).or_insert_with(|| {
                        let indice = posicoes.len();
                        posicoes.push(Vec3::from_array(vertice.posicao));
                        indice
                    })
                })
            })
            .collect();
        let mut incidentes = vec![Vec::new(); posicoes.len()];
        let mut normais = vec![Vec3::ZERO; posicoes.len()];
        for (indice, face) in faces.iter().enumerate() {
            let normal = normal_face(&posicoes, *face).normalize_or_zero();
            for &vertice in face {
                incidentes[vertice].push(indice);
                normais[vertice] += normal;
            }
        }
        normais.iter_mut().for_each(|n| *n = n.normalize_or_zero());
        Self {
            vertices,
            posicoes,
            normais,
            faces,
            incidentes,
            traco: HashMap::new(),
            historico: Vec::new(),
        }
    }

    pub fn alterada(&self) -> bool {
        !self.traco.is_empty() || !self.historico.is_empty()
    }

    pub fn concluir_traco(&mut self) {
        if !self.traco.is_empty() {
            self.historico.push(std::mem::take(&mut self.traco));
        }
    }

    pub fn desfazer(&mut self) -> bool {
        self.concluir_traco();
        let Some(antes) = self.historico.pop() else {
            return false;
        };
        let faces = self.faces_afetadas(antes.keys().copied());
        for (indice, posicao) in antes {
            self.posicoes[indice] = posicao;
        }
        self.atualizar_faces(faces);
        true
    }

    pub fn aplicar(&mut self, face: usize, ponto: Vec3, raio: f32, forca: f32, acao: Acao) -> bool {
        if let Acao::Reparar { vista, preencher } = acao {
            return self.reparar(face, ponto, raio, forca, vista, preencher);
        }
        let sementes = self.faces[face];
        let (frente, limite_busca, raio_busca) = match acao {
            Acao::Suavizar => (
                normal_face(&self.posicoes, sementes).normalize_or_zero(),
                0.35,
                raio,
            ),
            Acao::MediaAoRedor => (
                sementes
                    .into_iter()
                    .map(|v| self.normais[v])
                    .sum::<Vec3>()
                    .normalize_or_zero(),
                -0.15,
                raio * 1.35,
            ),
            Acao::Reparar { .. } => unreachable!(),
        };
        if frente == Vec3::ZERO {
            return false;
        }
        let mut fila = sementes.to_vec();
        let mut visitados = HashSet::new();
        while let Some(indice) = fila.pop() {
            if self.posicoes[indice].distance_squared(ponto) < raio_busca * raio_busca
                && self.normais[indice].dot(frente) > limite_busca
                && visitados.insert(indice)
            {
                fila.extend(self.incidentes[indice].iter().flat_map(|&f| self.faces[f]));
            }
        }

        let media = match acao {
            Acao::Suavizar => None,
            Acao::MediaAoRedor => self.media_ao_redor(&visitados, ponto, frente, raio),
            Acao::Reparar { .. } => unreachable!(),
        };
        let mut depois = Posicoes::new();
        for indice in visitados {
            let posicao = self.posicoes[indice];
            let distancia = posicao.distance(ponto);
            if distancia >= raio {
                continue;
            }
            let normal = self.normais[indice];
            let peso_borda = (1.0 - (distancia / raio).powi(2)).powi(2) * forca;
            let ajuste = match &media {
                None => {
                    if normal.dot(frente) <= 0.35 {
                        continue;
                    }
                    let vizinhos: HashSet<_> = self.incidentes[indice]
                        .iter()
                        .flat_map(|&f| self.faces[f])
                        .filter(|&v| v != indice)
                        .collect();
                    let mut soma = Vec3::ZERO;
                    let mut peso_total = 0.0;
                    let mut menor_aresta = f32::INFINITY;
                    for vizinho in vizinhos {
                        let delta = self.posicoes[vizinho] - posicao;
                        let comprimento = delta.length();
                        if comprimento > 1e-6 {
                            let peso = comprimento.recip();
                            soma += delta * peso;
                            peso_total += peso;
                            menor_aresta = menor_aresta.min(comprimento);
                        }
                    }
                    if peso_total == 0.0 {
                        continue;
                    }
                    let limite = (menor_aresta * 0.2).min(0.35);
                    normal * ((soma / peso_total).dot(normal) * peso_borda).clamp(-limite, limite)
                }
                Some(media) => {
                    if normal.dot(media.normal) <= 0.20 {
                        continue;
                    }
                    let altura = (media.ponto - posicao).dot(media.normal);
                    let limite = (raio * 0.15).min(0.5);
                    media.normal * (altura * peso_borda).clamp(-limite, limite)
                }
            };
            if ajuste.length_squared() > 1e-10 {
                depois.insert(indice, posicao + ajuste);
            }
        }
        let escalas: &[f32] = match acao {
            Acao::Suavizar => &[1.0],
            Acao::MediaAoRedor => &[1.0, 0.5, 0.25, 0.125],
            Acao::Reparar { .. } => unreachable!(),
        };
        self.aplicar_posicoes(depois, escalas)
    }

    fn reparar(
        &mut self,
        face: usize,
        ponto: Vec3,
        raio: f32,
        forca: f32,
        vista: Vec3,
        preencher: bool,
    ) -> bool {
        let lateral = |delta: Vec3| (delta - vista * delta.dot(vista)).length();
        let mut fila = self.faces[face].to_vec();
        let mut regiao = HashSet::new();
        let mut contorno = Vec::new();
        let mut normal = Vec3::ZERO;
        while let Some(indice) = fila.pop() {
            let delta = self.posicoes[indice] - ponto;
            let distancia = lateral(delta);
            let alinhamento = self.normais[indice].dot(vista);
            if distancia >= raio * 1.55
                || delta.dot(vista).abs() > raio * 1.75
                || alinhamento <= -0.20
                || !regiao.insert(indice)
            {
                continue;
            }
            fila.extend(self.incidentes[indice].iter().flat_map(|&f| self.faces[f]));
            if distancia >= raio * 0.9 && alinhamento > 0.4 {
                contorno.push(delta);
                normal += self.normais[indice] * alinhamento;
            }
        }
        if contorno.len() < 4 {
            return false;
        }
        let normal = normal.normalize_or_zero();
        // The median keeps deep slots and isolated spikes in the ring from driving the repair.
        let mut alturas: Vec<_> = contorno.iter().map(|delta| delta.dot(normal)).collect();
        alturas.sort_unstable_by(f32::total_cmp);
        let centro = alturas.len() / 2;
        let altura = (alturas[centro] + alturas[(alturas.len() - 1) / 2]) * 0.5;
        let sinal = if preencher { 1.0 } else { -1.0 };
        let limite = (raio * 0.6).min(1.5);
        let mut depois = Posicoes::new();
        for indice in regiao {
            let posicao = self.posicoes[indice];
            let delta = posicao - ponto;
            let distancia = lateral(delta);
            if distancia >= raio {
                continue;
            }
            let desvio = (altura - delta.dot(normal)) * sinal;
            if desvio <= 0.015 {
                continue;
            }
            let borda = (1.0 - (distancia / raio).powi(2)).powi(2);
            let deslocamento = desvio.min(limite) * borda * forca * sinal;
            if deslocamento.abs() > 1e-5 {
                depois.insert(indice, posicao + normal * deslocamento);
            }
        }
        self.aplicar_posicoes(depois, &[1.0, 0.5, 0.25, 0.125, 0.0625, 0.03125])
    }

    fn aplicar_posicoes(&mut self, depois: Posicoes, escalas: &[f32]) -> bool {
        if depois.is_empty() {
            return false;
        }
        let faces = self.faces_afetadas(depois.keys().copied());
        let validar = |escala| {
            faces.iter().all(|&face| {
                let ids = self.faces[face];
                let anterior = normal_face(&self.posicoes, ids);
                let [a, b, c] = ids.map(|v| {
                    let antes = self.posicoes[v];
                    antes.lerp(depois.get(&v).copied().unwrap_or(antes), escala)
                });
                let nova = (b - a).cross(c - a);
                nova.dot(anterior) > 0.15 * anterior.length_squared()
            })
        };
        let Some(escala) = escalas.iter().copied().find(|&escala| validar(escala)) else {
            return false;
        };
        for (indice, nova) in depois {
            self.traco.entry(indice).or_insert(self.posicoes[indice]);
            self.posicoes[indice] = self.posicoes[indice].lerp(nova, escala);
        }
        self.atualizar_faces(faces);
        true
    }

    fn media_ao_redor(
        &self,
        regiao: &HashSet<usize>,
        ponto: Vec3,
        frente: Vec3,
        raio: f32,
    ) -> Option<MediaLocal> {
        let mut centro = Vec3::ZERO;
        let mut normal = Vec3::ZERO;
        let mut peso_total = 0.0;
        let mut quantidade = 0;
        for &indice in regiao {
            if self.normais[indice].dot(frente) <= 0.2 {
                continue;
            }
            let posicao = self.posicoes[indice];
            let distancia = posicao.distance(ponto) / raio;
            let peso = (1.0 - (distancia - 0.95).abs() / 0.40).max(0.0);
            if peso > 0.0 {
                centro += (posicao - ponto) * peso;
                normal += self.normais[indice] * peso;
                peso_total += peso;
                quantidade += 1;
            }
        }
        if quantidade < 4 {
            return None;
        }
        Some(MediaLocal {
            ponto: ponto + centro / peso_total,
            normal: normal.normalize(),
        })
    }

    fn faces_afetadas(&self, ids: impl Iterator<Item = usize>) -> HashSet<usize> {
        ids.flat_map(|v| self.incidentes[v].iter().copied())
            .collect()
    }

    fn atualizar_faces(&mut self, faces: HashSet<usize>) {
        let vertices = Arc::make_mut(&mut self.vertices);
        for face in faces {
            let ids = self.faces[face];
            let normal = normal_face(&self.posicoes, ids).normalize_or_zero();
            let [x, y, z] = (normal * 127.0).to_array().map(|v| v.round() as i8);
            for (canto, indice) in ids.into_iter().enumerate() {
                vertices[face * 3 + canto] = Vertice {
                    posicao: self.posicoes[indice].to_array(),
                    normal: [x, y, z, 0],
                };
            }
        }
    }
}

fn normal_face(posicoes: &[Vec3], [a, b, c]: [usize; 3]) -> Vec3 {
    (posicoes[b] - posicoes[a]).cross(posicoes[c] - posicoes[a])
}

pub fn stl_revisado(
    original: &[u8],
    vertices_original: &[Vertice],
    vertices: &[Vertice],
) -> Vec<u8> {
    let mut resultado = original.to_vec();
    let (faces, _) = vertices.as_chunks::<3>();
    let (faces_originais, _) = vertices_original.as_chunks::<3>();
    for (face, (novos, antigos)) in faces.iter().zip(faces_originais).enumerate() {
        if novos
            .iter()
            .zip(antigos)
            .all(|(a, b)| a.posicao == b.posicao)
        {
            continue;
        }
        let pontos = novos.map(|v| Vec3::from_array(v.posicao));
        let normal = (pontos[1] - pontos[0])
            .cross(pontos[2] - pontos[0])
            .normalize_or_zero();
        let inicio = 84 + face * 50;
        for (i, valor) in normal
            .to_array()
            .into_iter()
            .chain(novos.iter().flat_map(|v| v.posicao))
            .enumerate()
        {
            let byte = inicio + i * 4;
            resultado[byte..byte + 4].copy_from_slice(&valor.to_le_bytes());
        }
    }
    resultado
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reparo_direcional_reduz_um_sulco_estreito_e_uma_saliência_sem_mover_o_contorno() {
        for desvio in [-1.1_f32, 1.1] {
            let ponto = |x: i32, y: i32| {
                let z = if x == 0 && y.abs() <= 3 { desvio } else { 0.0 };
                [x as f32 * 0.25, y as f32 * 0.25, z]
            };
            let mut vertices = Vec::new();
            let mut centro = 0;
            for x in -12..12 {
                for y in -12..12 {
                    if x == 0 && y == 0 {
                        centro = vertices.len();
                    }
                    let [a, b, c, d] = [
                        ponto(x, y),
                        ponto(x + 1, y),
                        ponto(x + 1, y + 1),
                        ponto(x, y + 1),
                    ];
                    vertices.extend([a, b, c, a, c, d].map(|posicao| Vertice {
                        posicao,
                        normal: [0, 0, 127, 0],
                    }));
                }
            }
            let acao = Acao::Reparar {
                vista: Vec3::Z,
                preencher: desvio < 0.0,
            };
            let mut edicao = Edicao::nova(vertices.clone().into());
            for _ in 0..5 {
                let ponto = Vec3::from_array(edicao.vertices[centro].posicao);
                assert!(edicao.aplicar(centro / 3, ponto, 1.6, 0.65, acao));
            }
            assert!(edicao.vertices[centro].posicao[2].abs() < desvio.abs() * 0.40);
            for (atual, original) in edicao.vertices.iter().zip(&vertices) {
                if original.posicao[2] == 0.0 {
                    assert_eq!(atual.posicao, original.posicao);
                }
            }
            assert!(edicao.desfazer());
            assert!(
                edicao
                    .vertices
                    .iter()
                    .zip(vertices.iter())
                    .all(|(a, b)| a.posicao == b.posicao)
            );
        }
    }

    #[test]
    fn media_local_corrige_altura_sem_perder_inclinacao_ou_tocar_outra_superficie() {
        let vertice = |posicao| Vertice {
            posicao,
            normal: [0, 0, 127, 0],
        };
        let ponto = |x: i32, y: i32| {
            let defeito = match (x, y) {
                (-4, 0) => 0.55,
                (4, 0) => -0.55,
                _ => 0.0,
            };
            [x as f32, y as f32, x as f32 * 0.25 + defeito]
        };
        let mut vertices = Vec::new();
        let mut centros = Vec::new();
        for x in -8..8 {
            for y in -4..4 {
                if y == 0 && (x == -4 || x == 4) {
                    centros.push(vertices.len());
                }
                let [a, b, c, d] = [
                    ponto(x, y),
                    ponto(x + 1, y),
                    ponto(x + 1, y + 1),
                    ponto(x, y + 1),
                ];
                vertices.extend([a, b, c, a, c, d].map(vertice));
            }
        }
        let outra = [[-4.2, -0.2, -1.25], [-3.8, -0.2, -1.25], [-4.0, 0.2, -1.25]];
        let inicio_outra = vertices.len();
        vertices.extend(outra.map(vertice));
        let mut edicao = Edicao::nova(vertices.clone().into());
        let face_inclinada = (8 * 8 + 4) * 2;
        assert!(!edicao.aplicar(face_inclinada, Vec3::ZERO, 1.5, 0.8, Acao::MediaAoRedor));

        for indice in centros {
            let antes = vertices[indice].posicao;
            assert!(edicao.aplicar(
                indice / 3,
                Vec3::from_array(antes),
                2.3,
                0.8,
                Acao::MediaAoRedor
            ));
            let depois = edicao.vertices[indice].posicao;
            assert!((depois[2] - 0.25 * depois[0]).abs() < (antes[2] - 0.25 * antes[0]).abs());
        }
        for (atual, original) in edicao.vertices[inicio_outra..].iter().zip(outra) {
            assert_eq!(atual.posicao, original);
        }
        assert!(edicao.desfazer());
        assert!(
            edicao
                .vertices
                .iter()
                .zip(vertices)
                .all(|(a, b)| a.posicao == b.posicao)
        );
    }

    #[test]
    fn reduz_pico_e_depressao_sem_alterar_a_borda_e_desfaz_o_traco() {
        for z in [-0.3, 0.3] {
            let centro = [0.0, 0.0, z];
            let borda = [
                [-1.0, 0.0, 0.0],
                [0.0, -1.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
            ];
            let vertices: Arc<[Vertice]> = (0..4)
                .flat_map(|i| [centro, borda[i], borda[(i + 1) % 4]])
                .map(|posicao| Vertice {
                    posicao,
                    normal: [0, 0, 127, 0],
                })
                .collect::<Vec<_>>()
                .into();
            let mut edicao = Edicao::nova(Arc::clone(&vertices));
            assert!(edicao.aplicar(0, Vec3::from_array(centro), 0.8, 1.0, Acao::Suavizar));
            assert!(edicao.vertices[0].posicao[2].abs() < z.abs());
            for i in 0..4 {
                assert_eq!(edicao.vertices[i * 3].posicao, edicao.vertices[0].posicao);
                assert_eq!(
                    edicao.vertices[i * 3 + 1].posicao,
                    vertices[i * 3 + 1].posicao
                );
                assert_eq!(
                    edicao.vertices[i * 3 + 2].posicao,
                    vertices[i * 3 + 2].posicao
                );
            }
            assert!(edicao.desfazer());
            assert!(!edicao.alterada());
            assert!(
                edicao
                    .vertices
                    .iter()
                    .zip(vertices.iter())
                    .all(|(a, b)| a.posicao == b.posicao)
            );
        }
    }
}
