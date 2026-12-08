"""Fechamento local de perfurações. Não recupera anatomia ausente.
Dependências: numpy scipy trimesh scikit-image manifold3d matplotlib.
Uso: python reparar_osso.py
Entradas preservadas; saídas em resultados_python/.
"""
from pathlib import Path
import argparse
import io
import json
import shutil
import numpy as np
import trimesh
from scipy import ndimage as ndi
from skimage.measure import marching_cubes

OUT = Path('resultados_python')
PITCH = 0.4
Z_START, Z_FULL = 28.0, 38.0
APP_HEIGHTS = (-70, -45, -20, 5, 24, 28, 32, 48, 60, 70)

def log(*args):
    print(*args, flush=True)

def surface(matrix, origin):
    vertices, faces, _, _ = marching_cubes(matrix.astype(np.float32), level=0.5, spacing=(PITCH,)*3, allow_degenerate=False)
    mesh = trimesh.Trimesh(vertices + origin, faces, process=True)
    mesh.fix_normals(multibody=True)
    return mesh

def run(app_levels=None, *, app_indices=range(1, 9)):
    OUT.mkdir(exist_ok=True)
    input_path = Path('modelo_reparado.stl')
    original = trimesh.load(input_path, force='mesh')
    assert original.is_volume, 'Entrada deve ser um volume fechado e orientado.'
    if app_levels is None:
        variants = [
            (1.6, Z_START, OUT/'osso_cabeca_leve.stl'),
            (3.2, Z_START, OUT/'osso_cabeca_forte.stl'),
        ]
        report_path = OUT/'verificacao.json'
    else:
        app_levels.mkdir(parents=True, exist_ok=True)
        for index, source in [
            (0, input_path),
            (4, OUT/'osso_cabeca_leve.stl'),
            (8, OUT/'osso_cabeca_forte.stl'),
        ]:
            shutil.copyfile(source, app_levels/f'nivel_{index}.stl')
        variants = [
            (index*4/10, height,
             app_levels/(f'nivel_{index}.stl' if height == Z_START else f'z{height}_nivel_{index}.stl'))
            for index in app_indices
            for height in APP_HEIGHTS[:-1]
            if height != Z_START or index not in (4, 8)
        ]
        report_path = app_levels/'verificacao.json'
    log('Voxelização', PITCH, 'mm')
    cache=OUT/'grade_original.npz'
    if cache.exists():
        data=np.load(cache); base=data['base'];origin=data['origin']
    else:
        vox=original.voxelized(PITCH).fill()
        # Padding maior que o raio de fechamento.
        pad=12
        base=np.pad(vox.matrix, pad)
        origin=vox.transform[:3,3]-PITCH*pad
        np.savez_compressed(cache,base=base,origin=origin)
    log('Grade',base.shape,'voxels ocupados',int(base.sum()))
    z=origin[2]+np.arange(base.shape[2])*PITCH
    # EDT: dilation then erosion, with physical distance in mm.
    outside=ndi.distance_transform_edt(~base,sampling=PITCH)
    reports=[]
    last_radius = None
    for radius,height,path in variants:
        full_height = height if height == APP_HEIGHTS[0] else height + (Z_FULL-Z_START)
        ramp = np.ones_like(z) if height == full_height else np.clip((z-height)/(full_height-height),0,1)
        log('Fechamento',path.name,'raio',radius,'mm','a partir de Z',height,'mm')
        if radius != last_radius:
            dilated=outside<=radius
            inside=ndi.distance_transform_edt(dilated,sampling=PITCH)
            closed=inside>radius
            del inside,dilated
            last_radius = radius
        # Local closing, with smoothly increasing strength toward the head.
        added=closed & ~base
        added &= outside <= (radius*ramp[None,None,:])
        added[:,:,z<=height]=False
        # Reconstruct the solid above the cutoff and union it with the input.
        # This also adds a voxel-scale surface allowance above the cutoff;
        # the lower region is never remeshed.
        local=(base | added)
        local[:,:,z<=height]=False
        coords=np.argwhere(local)
        lo=coords.min(0)-1;hi=coords.max(0)+2
        crop=local[tuple(slice(a,b) for a,b in zip(lo,hi))]
        crop=np.pad(crop,2)
        # Verify all original triangles wholly below the edit region survive
        # unchanged at STL float32 precision (independent from face numbering).
        def keys(mesh):
            triangles=mesh.triangles[np.max(mesh.triangles[:,:,2],axis=1)<height-0.01].astype(np.float32)
            return {tuple(sorted(map(tuple,t))) for t in triangles}
        before = keys(original)
        for sigma in (0.65, 0.66, 0.64, 0.68, 0.625):
            field = ndi.gaussian_filter(crop.astype(np.float32), sigma=sigma)
            patch = surface(field, origin+(lo-2)*PITCH)
            if patch.is_volume:
                result = trimesh.boolean.union([original, patch], engine='manifold')
                payload = result.export(file_type='stl')
                saved = trimesh.load(io.BytesIO(payload), file_type='stl', force='mesh')
                if saved.is_volume and keys(saved) == before:
                    path.write_bytes(payload)
                    break
            log('Rejeitada após validação da geometria com sigma', sigma)
        else:
            raise RuntimeError(f'A malha {path.name} não passou na validação geométrica')
        unique,counts=np.unique(np.sort(saved.edges,axis=1),axis=0,return_counts=True)
        report={'file':str(path),'radius_mm':radius,'grid_mm':PITCH,'edit_above_z_mm':height,'full_strength_above_z_mm':full_height,'smoothing_sigma':sigma,'added_voxels':int(added.sum()),'added_voxel_volume_mm3':float(added.sum()*PITCH**3),'volume_before_mm3':float(original.volume),'volume_after_mm3':float(saved.volume),'faces':len(saved.faces),'boundary_edges':int((counts==1).sum()),'nonmanifold_edges':int((counts>2).sum()),'watertight':bool(saved.is_watertight),'consistent_winding':bool(saved.is_winding_consistent),'unchanged_lower_triangles':len(before),'lower_geometry_exactly_preserved':True}
        reports.append(report);log(json.dumps(report))
    report_path.write_text(json.dumps({'input':str(input_path),'variants':reports,'limitations':['Reconstruction is an approximation, not recovered anatomy.','No certification of anatomical accuracy or printability.','Original input already contains one connected surface; inspect bone gaps visually.']},indent=2)+'\n')

if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--niveis-app', type=Path, metavar='PASTA',
                        help='prepara as malhas do aplicativo para toda a extensão em Z')
    run(parser.parse_args().niveis_app)
