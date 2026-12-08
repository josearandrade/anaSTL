use std::{
    fs,
    io::{self, Write},
    path::Path,
    sync::Arc,
};

use bytemuck::{Pod, Zeroable};
use glam::Vec3;

pub const NIVEIS: usize = 9;
pub const ALTURAS: [i32; 10] = [-70, -45, -20, 5, 24, 28, 32, 48, 60, 70];
pub const ALTURA_PADRAO: usize = 5;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Vertice {
    pub posicao: [f32; 3],
    pub normal: [i8; 4],
}

pub struct Malha {
    pub indice: usize,
    pub vertices: Arc<[Vertice]>,
    pub stl: Vec<u8>,
}

pub struct Malhas {
    arquivos: Vec<std::path::PathBuf>,
    pub original: Arc<Malha>,
    pub centro: Vec3,
    pub meia_extensao_plano: [f32; 2],
    pub capacidade_vertices: u64,
}

pub fn indice_malha(altura: usize, nivel: usize) -> usize {
    if nivel == 0 || altura == ALTURAS.len() - 1 {
        0
    } else {
        altura * (NIVEIS - 1) + nivel
    }
}

impl Malhas {
    pub fn carregar(pasta: &Path, max_buffer_bytes: u64) -> Result<Self, String> {
        let nomes = std::iter::once("nivel_0.stl".to_owned()).chain(
            ALTURAS[..ALTURAS.len() - 1]
                .iter()
                .enumerate()
                .flat_map(|(altura, z)| {
                    (1..NIVEIS).map(move |nivel| {
                        if altura == ALTURA_PADRAO {
                            format!("nivel_{nivel}.stl")
                        } else {
                            format!("z{z}_nivel_{nivel}.stl")
                        }
                    })
                }),
        );
        let arquivos: Vec<_> = nomes.map(|nome| pasta.join(nome)).collect();
        let mut capacidade_vertices = 0;
        for path in &arquivos {
            let bytes = fs::metadata(path)
                .map_err(|err| format!("{}: {err}", path.display()))?
                .len();
            let tamanho = bytes
                .checked_sub(84)
                .filter(|v| *v > 0 && v % 50 == 0)
                .and_then(|faces| (faces / 50).checked_mul((3 * size_of::<Vertice>()) as u64))
                .filter(|v| *v <= max_buffer_bytes)
                .ok_or_else(|| {
                    format!(
                        "{}: tamanho STL inválido ou acima do limite da GPU",
                        path.display()
                    )
                })?;
            capacidade_vertices = capacidade_vertices.max(tamanho);
        }
        let original = Arc::new(Malha::ler(&arquivos[0], 0, capacidade_vertices)?);
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        for vertice in original.vertices.iter() {
            let ponto = Vec3::from_array(vertice.posicao);
            min = min.min(ponto);
            max = max.max(ponto);
        }
        let centro = (min + max) / 2.0;
        let margem = (max - min) / 2.0 + Vec3::splat(5.0);
        Ok(Self {
            arquivos,
            original,
            centro,
            meia_extensao_plano: [margem.x, margem.y],
            capacidade_vertices,
        })
    }

    pub fn ler_nivel(&self, indice: usize) -> Result<Arc<Malha>, String> {
        if indice == 0 {
            return Ok(Arc::clone(&self.original));
        }
        Malha::ler(&self.arquivos[indice], indice, self.capacidade_vertices).map(Arc::new)
    }
}

impl Malha {
    fn ler(arquivo: &Path, indice: usize, capacidade: u64) -> Result<Self, String> {
        let stl = fs::read(arquivo).map_err(|err| format!("{}: {err}", arquivo.display()))?;
        let vertices = ler_stl(&stl).map_err(|err| format!("{}: {err}", arquivo.display()))?;
        if (vertices.len() * size_of::<Vertice>()) as u64 > capacidade {
            return Err(format!(
                "{}: tamanho alterado após a abertura",
                arquivo.display()
            ));
        }
        Ok(Self {
            indice,
            vertices: vertices.into(),
            stl,
        })
    }
}

pub fn atingir(
    vertices: &[Vertice],
    origem: Vec3,
    direcao: Vec3,
    alcance: f32,
) -> Option<(usize, Vec3)> {
    let mut menor = alcance;
    let mut atingida = None;
    let (faces, _) = vertices.as_chunks::<3>();
    for (indice, face) in faces.iter().enumerate() {
        let a = Vec3::from_array(face[0].posicao);
        let ab = Vec3::from_array(face[1].posicao) - a;
        let ac = Vec3::from_array(face[2].posicao) - a;
        let p = direcao.cross(ac);
        let determinante = ab.dot(p);
        if determinante.abs() < 1e-8 {
            continue;
        }
        let inverso = determinante.recip();
        let deslocamento = origem - a;
        let u = deslocamento.dot(p) * inverso;
        if !(0.0..=1.0).contains(&u) {
            continue;
        }
        let q = deslocamento.cross(ab);
        let v = direcao.dot(q) * inverso;
        if !(0.0..=1.0 - u).contains(&v) {
            continue;
        }
        let distancia = ac.dot(q) * inverso;
        if distancia >= 0.0 && distancia < menor {
            menor = distancia;
            atingida = Some(indice);
        }
    }
    atingida.map(|indice| (indice, origem + direcao * menor))
}

pub(crate) fn ler_stl(stl: &[u8]) -> Result<Vec<Vertice>, &'static str> {
    let triangulos = stl.get(80..84).ok_or("cabeçalho STL incompleto")?;
    let quantidade = u32::from_le_bytes(triangulos.try_into().unwrap()) as usize;
    if quantidade == 0 || quantidade > (u32::MAX / 3) as usize || stl.len() != 84 + 50 * quantidade
    {
        return Err("tamanho incompatível com o número de triângulos do STL binário");
    }

    let mut vertices = Vec::with_capacity(quantidade * 3);
    let (faces, _) = stl[84..].as_chunks::<50>();
    for face in faces {
        let pontos: [Vec3; 3] = std::array::from_fn(|vertice| {
            Vec3::from_array(std::array::from_fn(|eixo| {
                let inicio = 12 + vertice * 12 + eixo * 4;
                f32::from_le_bytes(face[inicio..inicio + 4].try_into().unwrap())
            }))
        });
        if pontos.iter().any(|ponto| !ponto.is_finite()) {
            return Err("coordenada inválida em um triângulo");
        }
        let direcao = (pontos[1] - pontos[0])
            .cross(pontos[2] - pontos[0])
            .normalize_or_zero();
        let mut normal = [0; 4];
        for (destino, valor) in normal.iter_mut().zip(direcao.to_array()) {
            *destino = (valor * 127.0).round() as i8;
        }
        vertices.extend(pontos.map(|ponto| Vertice {
            posicao: ponto.to_array(),
            normal,
        }));
    }
    Ok(vertices)
}

pub fn exportar(
    stl: &[u8],
    destino: &Path,
    substituir: bool,
    pasta_malhas: &Path,
) -> io::Result<()> {
    let pasta = destino
        .parent()
        .ok_or_else(|| io::Error::other("pasta de destino inválida"))?;
    if fs::canonicalize(pasta)? == fs::canonicalize(pasta_malhas)? {
        return Err(io::Error::other(
            "escolha uma pasta fora da coleção de malhas do aplicativo",
        ));
    }
    let mut temporario = tempfile::NamedTempFile::new_in(pasta)?;
    temporario.write_all(stl)?;
    temporario.as_file().sync_all()?;
    if substituir {
        temporario.persist(destino)?;
    } else {
        temporario.persist_noclobber(destino)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn foco_encontra_a_superficie_visivel_mais_proxima() {
        let vertices = [0.0, 2.0]
            .into_iter()
            .flat_map(|z| [[0.0, 0.0, z], [1.0, 0.0, z], [0.0, 1.0, z]])
            .map(|posicao| Vertice {
                posicao,
                normal: [0; 4],
            })
            .collect::<Vec<_>>();
        let malha = Malha {
            indice: 0,
            vertices: vertices.into(),
            stl: Vec::new(),
        };
        assert_eq!(
            atingir(&malha.vertices, Vec3::new(0.25, 0.25, 5.0), -Vec3::Z, 10.0),
            Some((1, Vec3::new(0.25, 0.25, 2.0))),
        );
        assert_eq!(
            atingir(&malha.vertices, Vec3::new(2.0, 2.0, 5.0), -Vec3::Z, 10.0),
            None
        );
    }

    #[test]
    fn rejeita_stl_truncado_e_coordenadas_invalidas() {
        let mut stl = vec![0; 134];
        stl[80] = 1;
        assert_eq!(ler_stl(&stl).unwrap().len(), 3);
        assert!(ler_stl(&stl[..133]).is_err());
        stl[96..100].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(ler_stl(&stl).is_err());
    }

    #[test]
    fn exporta_os_bytes_e_respeita_destinos_existentes() {
        let pasta_malhas = tempfile::tempdir().unwrap();
        let pasta_saida = tempfile::tempdir().unwrap();
        let destino = pasta_saida.path().join("saida.stl");
        exportar(b"primeira", &destino, false, pasta_malhas.path()).unwrap();
        assert!(exportar(b"segunda", &destino, false, pasta_malhas.path()).is_err());
        assert_eq!(fs::read(&destino).unwrap(), b"primeira");
        exportar(b"segunda", &destino, true, pasta_malhas.path()).unwrap();
        assert_eq!(fs::read(&destino).unwrap(), b"segunda");
        assert!(
            exportar(
                b"x",
                &pasta_saida.path().join("ausente/saida.stl"),
                false,
                pasta_malhas.path()
            )
            .is_err()
        );
        assert!(
            exportar(
                b"x",
                &pasta_malhas.path().join("nivel_0.stl"),
                true,
                pasta_malhas.path()
            )
            .is_err()
        );
    }
}
