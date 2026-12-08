use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use glam::{DVec2, DVec3, Vec3};

use crate::{
    malhas::{Malha, Vertice, ler_stl},
    pincel::stl_revisado,
};

const CORTE_ABERTO: &str = "O corte não formou um contorno fechado.";

type Face = [usize; 3];
type Aresta = (usize, usize);

fn aresta(a: usize, b: usize) -> Aresta {
    (a.min(b), a.max(b))
}

struct Topologia {
    posicoes: Vec<Vec3>,
    faces: Vec<Face>,
    incidentes: Vec<Vec<usize>>,
}

#[derive(Clone, Copy)]
struct Plano {
    base: Vec3,
    normal: Vec3,
}

impl Plano {
    fn altura(self, ponto: Vec3) -> f32 {
        (ponto - self.base).dot(self.normal) - 0.025
    }

    fn raio2(self, ponta: Vec3, ponto: Vec3) -> f32 {
        let delta = ponto - ponta;
        (delta - self.normal * delta.dot(self.normal)).length_squared()
    }
}

impl Topologia {
    fn nova(vertices: &[Vertice]) -> Self {
        let mut posicoes = Vec::new();
        let mut indice_por_posicao = HashMap::new();
        let faces: Vec<Face> = vertices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|face| {
                face.map(|v| {
                    let chave = v.posicao.map(|f| if f == 0.0 { 0 } else { f.to_bits() });
                    *indice_por_posicao.entry(chave).or_insert_with(|| {
                        let id = posicoes.len();
                        posicoes.push(Vec3::from_array(v.posicao));
                        id
                    })
                })
            })
            .collect();
        let mut incidentes = vec![Vec::new(); posicoes.len()];
        for (i, face) in faces.iter().enumerate() {
            for &v in face {
                incidentes[v].push(i);
            }
        }
        Self {
            posicoes,
            faces,
            incidentes,
        }
    }

    fn secao(
        &self,
        plano: Plano,
        ponta: Vec3,
        face_ponta: usize,
        raio: f32,
    ) -> Option<(HashSet<usize>, f32)> {
        let mut fila = vec![face_ponta];
        let mut atingidas = HashSet::new();
        let mut alcance: f32 = 0.0;
        let mut intersecoes = 0;
        let raio2 = raio * raio;
        while let Some(i) = fila.pop() {
            if !atingidas.insert(i) {
                continue;
            }
            if atingidas.len() > 60_000 {
                return None;
            }
            let [a, b, c] = self.faces[i].map(|v| self.posicoes[v]);
            let alturas = [a, b, c].map(|p| plano.altura(p));
            for k in 0..3 {
                let proximo = (k + 1) % 3;
                if alturas[k] > 0.0 {
                    let v = self.faces[i][k];
                    if plano.raio2(ponta, self.posicoes[v]) > raio2 {
                        return None;
                    }
                    fila.extend(self.incidentes[v].iter().copied());
                }
                if (alturas[k] > 0.0) != (alturas[proximo] > 0.0) {
                    let p = [a, b, c][k].lerp(
                        [a, b, c][proximo],
                        alturas[k] / (alturas[k] - alturas[proximo]),
                    );
                    alcance = alcance.max(plano.raio2(ponta, p));
                    intersecoes += 1;
                    if alcance > raio2 {
                        return None;
                    }
                }
            }
        }
        (intersecoes >= 6).then(|| (atingidas, alcance.sqrt()))
    }
}

pub fn corte_automatico(
    original: &Malha,
    vertices: &[Vertice],
    ponta: Vec3,
    face_ponta: usize,
    cima: Vec3,
    vista: Vec3,
    raio: f32,
) -> Result<Malha, &'static str> {
    let topologia = Topologia::nova(vertices);
    let lateral = cima.cross(vista).normalize();
    let direcoes = [
        cima,
        Vec3::Z,
        -Vec3::Z,
        Vec3::X,
        -Vec3::X,
        Vec3::Y,
        -Vec3::Y,
        (cima + vista * 0.5).normalize(),
        (cima - vista * 0.5).normalize(),
        (cima + vista * 0.95).normalize(),
        (cima - vista * 0.95).normalize(),
        (cima + lateral * 0.5).normalize(),
        (cima - lateral * 0.5).normalize(),
        (cima + lateral * 0.5 + vista * 0.5).normalize(),
        (cima + lateral * 0.5 - vista * 0.5).normalize(),
        (cima - lateral * 0.5 + vista * 0.5).normalize(),
        (cima - lateral * 0.5 - vista * 0.5).normalize(),
    ];
    let passo = (raio * 0.12).clamp(0.16, 0.8);
    let distancia_maxima = (raio * 5.0 + 4.0).min(38.0);
    let mut candidatos = Vec::new();
    for normal in direcoes {
        let alinhamento = normal.dot(cima);
        if alinhamento < 0.45 {
            continue;
        }
        let plano = |distancia| Plano {
            base: ponta - normal * distancia,
            normal,
        };
        let medir = |distancia| topologia.secao(plano(distancia), ponta, face_ponta, raio);
        let mut aceito = 0.0;
        let mut alcance = 0.0;
        let mut proximo = passo;
        while proximo <= distancia_maxima {
            let Some((_, largura)) = medir(proximo) else {
                break;
            };
            aceito = proximo;
            alcance = largura;
            proximo += passo;
        }
        // A local tip ends where the section joins the broader body.
        if aceito == 0.0 || proximo > distancia_maxima {
            continue;
        }
        let mut rejeitado = proximo;
        for _ in 0..6 {
            let meio = (aceito + rejeitado) * 0.5;
            if let Some((_, largura)) = medir(meio) {
                aceito = meio;
                alcance = largura;
            } else {
                rejeitado = meio;
            }
        }
        for folga in [0.015, 0.08, 0.18] {
            let distancia = aceito - folga;
            if distancia * alinhamento >= (0.45 * alcance).max(0.30) {
                candidatos.push((distancia * alinhamento, plano(distancia)));
            }
        }
    }
    candidatos.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
    for (_, plano) in candidatos.into_iter().take(10) {
        if let Some((atingidas, _)) = topologia.secao(plano, ponta, face_ponta, raio)
            && let Ok(cortada) = executar(original, vertices, &topologia, plano, atingidas)
        {
            return Ok(cortada);
        }
    }
    Err(
        "Não encontrei uma base isolada nesse raio. Aproxime e clique mais perto da extremidade, ou ajuste o raio.",
    )
}

fn executar(
    original: &Malha,
    vertices: &[Vertice],
    topologia: &Topologia,
    plano: Plano,
    atingidas: HashSet<usize>,
) -> Result<Malha, &'static str> {
    let faces = &topologia.faces;
    let mut posicoes = topologia.posicoes.clone();
    let Plano { base, normal } = plano;
    let acima: Vec<_> = posicoes.iter().map(|&p| plano.altura(p) > 0.0).collect();

    let mut intersecoes = HashMap::<Aresta, usize>::new();
    let mut contorno = HashMap::new();
    let mut entradas = HashSet::new();
    let mut novas = Vec::new();
    for &i in &atingidas {
        let face = faces[i];
        let mut recorte = Vec::with_capacity(4);
        let mut corte = Vec::with_capacity(2);
        for canto in 0..3 {
            let a = face[canto];
            let b = face[(canto + 1) % 3];
            if !acima[a] {
                recorte.push(a);
            }
            if acima[a] != acima[b] {
                let id = *intersecoes.entry(aresta(a, b)).or_insert_with(|| {
                    let (u, v) = aresta(a, b);
                    let (p, q) = (posicoes[u].as_dvec3(), posicoes[v].as_dvec3());
                    let h = |p: DVec3| (p - base.as_dvec3()).dot(normal.as_dvec3()) - 0.025;
                    let t = h(p) / (h(p) - h(q));
                    let id = posicoes.len();
                    posicoes.push(p.lerp(q, t).as_vec3());
                    id
                });
                recorte.push(id);
                corte.push((id, acima[a]));
            }
        }
        if let [(primeiro, dentro), (segundo, _)] = corte[..] {
            // Reverse the clipped face edge so the cap meets it with opposite winding.
            let (de, para) = if dentro {
                (primeiro, segundo)
            } else {
                (segundo, primeiro)
            };
            if contorno.insert(de, para).is_some() || !entradas.insert(para) {
                return Err(CORTE_ABERTO);
            }
        }
        if let Some((inicio, resto)) = recorte.split_first() {
            novas.extend(resto.windows(2).map(|par| [*inicio, par[0], par[1]]));
        }
    }

    let inicio = *contorno.keys().min().ok_or(CORTE_ABERTO)?;
    let mut anel = vec![inicio];
    let mut proximo = contorno[&inicio];
    while proximo != inicio {
        if anel.len() >= contorno.len() {
            return Err(CORTE_ABERTO);
        }
        anel.push(proximo);
        proximo = *contorno.get(&proximo).ok_or(CORTE_ABERTO)?;
    }
    if anel.len() != contorno.len() || anel.len() < 3 {
        return Err("O corte encontrou mais de uma abertura.");
    }

    let u = normal.any_orthonormal_vector().as_dvec3();
    let v = normal.as_dvec3().cross(u);
    let plano: Vec<_> = anel
        .iter()
        .map(|&id| {
            let p = posicoes[id].as_dvec3() - base.as_dvec3();
            DVec2::new(p.dot(u), p.dot(v))
        })
        .collect();
    novas.extend(triangular_tampa(&anel, &plano).ok_or(CORTE_ABERTO)?);

    // Validate the affected edges, including the edges of the cap and adjacent original faces.
    let tocadas: HashSet<_> = atingidas
        .iter()
        .flat_map(|&i| arestas(faces[i]))
        .chain(novas.iter().flat_map(|&f| arestas(f)))
        .map(|(a, b)| aresta(a, b))
        .collect();
    let mut usos = HashMap::<Aresta, (u32, i32)>::new();
    for face in faces
        .iter()
        .enumerate()
        .filter_map(|(i, &f)| (!atingidas.contains(&i)).then_some(f))
        .chain(novas.iter().copied())
    {
        for (a, b) in arestas(face) {
            let chave = aresta(a, b);
            if tocadas.contains(&chave) {
                let (quantidade, orientacao) = usos.entry(chave).or_default();
                *quantidade += 1;
                *orientacao += if a < b { 1 } else { -1 };
            }
        }
    }
    if usos.values().any(|&uso| uso != (2, 0)) {
        return Err(CORTE_ABERTO);
    }
    let total = faces.len() - atingidas.len() + novas.len();
    let mut stl = Vec::with_capacity(84 + 50 * total);
    stl.extend_from_slice(&original.stl[..80]);
    stl.extend_from_slice(&(total as u32).to_le_bytes());

    let editado = (!std::ptr::eq(vertices.as_ptr(), original.vertices.as_ptr()))
        .then(|| stl_revisado(&original.stl, &original.vertices, vertices));
    let anterior = editado.as_deref().unwrap_or(&original.stl);
    for i in 0..faces.len() {
        if !atingidas.contains(&i) {
            let byte = 84 + i * 50;
            stl.extend_from_slice(&anterior[byte..byte + 50]);
        }
    }
    for face in novas {
        let [a, b, c] = face.map(|id| posicoes[id]);
        let normal = (b - a).cross(c - a).normalize_or_zero();
        if normal == Vec3::ZERO {
            return Err(CORTE_ABERTO);
        }
        for valor in normal
            .to_array()
            .into_iter()
            .chain([a, b, c].into_iter().flat_map(|p| p.to_array()))
        {
            stl.extend_from_slice(&valor.to_le_bytes());
        }
        stl.extend_from_slice(&[0, 0]);
    }
    Ok(Malha {
        indice: original.indice,
        vertices: Arc::from(ler_stl(&stl)?),
        stl,
    })
}

fn arestas([a, b, c]: Face) -> [Aresta; 3] {
    [(a, b), (b, c), (c, a)]
}

fn triangular_tampa(anel: &[usize], plano: &[DVec2]) -> Option<Vec<Face>> {
    const EPS: f64 = 1e-12;
    let area: f64 = (0..plano.len())
        .map(|i| plano[i].perp_dot(plano[(i + 1) % plano.len()]))
        .sum();
    if area <= EPS {
        return None;
    }
    let orientacao = |a: DVec2, b: DVec2, c: DVec2| (b - a).perp_dot(c - a);
    let mut indices: Vec<_> = (0..anel.len()).collect();
    let mut triangulos = Vec::with_capacity(anel.len() - 2);
    while indices.len() > 3 {
        let n = indices.len();
        let i = (0..n).find(|&i| {
            let [ai, bi, ci] = [indices[(i + n - 1) % n], indices[i], indices[(i + 1) % n]];
            let [a, b, c] = [plano[ai], plano[bi], plano[ci]];
            orientacao(a, b, c) > EPS
                && !indices.iter().copied().any(|outro| {
                    if [ai, bi, ci].contains(&outro) {
                        return false;
                    }
                    let p = plano[outro];
                    orientacao(a, b, p) >= -EPS
                        && orientacao(b, c, p) >= -EPS
                        && orientacao(c, a, p) >= -EPS
                })
        })?;
        triangulos.push([
            anel[indices[(i + n - 1) % n]],
            anel[indices[i]],
            anel[indices[(i + 1) % n]],
        ]);
        indices.remove(i);
    }
    let [a, b, c] = [indices[0], indices[1], indices[2]];
    if orientacao(plano[a], plano[b], plano[c]) <= EPS {
        return None;
    }
    triangulos.push([anel[a], anel[b], anel[c]]);
    Some(triangulos)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn amostra() -> (Malha, usize) {
        let superior =
            [[-2., -2., 0.], [2., -2., 0.], [2., 2., 0.], [-2., 2., 0.]].map(Vec3::from_array);
        let inferior = superior.map(|p| p - Vec3::Z);
        let base = superior.map(|p| p * 0.2);
        let ponta = Vec3::Z * 2.0;
        let mut faces = vec![
            [inferior[0], inferior[2], inferior[1]],
            [inferior[0], inferior[3], inferior[2]],
        ];
        for i in 0..4 {
            let j = (i + 1) % 4;
            faces.extend([
                [inferior[i], inferior[j], superior[j]],
                [inferior[i], superior[j], superior[i]],
                [superior[i], superior[j], base[j]],
                [superior[i], base[j], base[i]],
            ]);
        }
        let face_ponta = faces.len();
        faces.extend((0..4).map(|i| [base[i], base[(i + 1) % 4], ponta]));
        let mut stl = vec![0; 80];
        stl.extend_from_slice(&(faces.len() as u32).to_le_bytes());
        for [a, b, c] in faces {
            for valor in (b - a)
                .cross(c - a)
                .normalize()
                .to_array()
                .into_iter()
                .chain([a, b, c].into_iter().flat_map(|p| p.to_array()))
            {
                stl.extend_from_slice(&valor.to_le_bytes());
            }
            stl.extend_from_slice(&[0, 0]);
        }
        (
            Malha {
                indice: 0,
                vertices: ler_stl(&stl).unwrap().into(),
                stl,
            },
            face_ponta,
        )
    }

    #[test]
    fn remove_espicula_fecha_tampa_e_preserva_faces_abaixo() {
        let (original, face) = amostra();
        let cortada = corte_automatico(
            &original,
            &original.vertices,
            Vec3::new(0.0, -0.04, 1.8),
            face,
            Vec3::Z,
            -Vec3::Y,
            1.4,
        )
        .unwrap();
        assert!(cortada.vertices.iter().all(|v| v.posicao[2] <= 0.08));
        let abaixo = 84 + face * 50;
        assert_eq!(cortada.stl[..80], original.stl[..80]);
        assert_eq!(cortada.stl[84..abaixo], original.stl[84..abaixo]);

        let mut bordas = HashMap::new();
        for face in cortada.vertices.as_chunks::<3>().0 {
            let face = face.map(|v| v.posicao.map(|p| if p == 0.0 { 0 } else { p.to_bits() }));
            for (a, b) in [(face[0], face[1]), (face[1], face[2]), (face[2], face[0])] {
                let (total, sentido): &mut (u32, i32) =
                    bordas.entry((a.min(b), a.max(b))).or_default();
                *total += 1;
                *sentido += if a < b { 1 } else { -1 };
            }
        }
        assert!(bordas.values().all(|&arestas| arestas == (2, 0)));
    }

    #[test]
    fn rejeita_corte_que_sairia_da_regiao_local() {
        let (original, _) = amostra();
        assert!(
            corte_automatico(
                &original,
                &original.vertices,
                Vec3::new(-1.0, 0.0, 0.0),
                5,
                Vec3::Z,
                -Vec3::Y,
                1.0,
            )
            .is_err()
        );
    }
}
