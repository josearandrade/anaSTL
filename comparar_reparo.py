"""Renderização comparável das variantes, com iluminação e câmera fixas."""
from pathlib import Path
import matplotlib
matplotlib.use('Agg')
import matplotlib.pyplot as plt
from matplotlib.colors import LightSource
from mpl_toolkits.mplot3d.art3d import Poly3DCollection
import trimesh,numpy as np
out=Path('resultados_python')
files=[('Original','modelo_reparado.stl'),('Preenchimento leve',out/'osso_cabeca_leve.stl'),('Preenchimento forte',out/'osso_cabeca_forte.stl')]
fig=plt.figure(figsize=(15,10),facecolor='#19202b')
for col,(title,path) in enumerate(files):
 m=trimesh.load(path,force='mesh');tri=m.triangles[np.max(m.triangles[:,:,2],axis=1)>25]
 for row,az in enumerate([0,180]):
  ax=fig.add_subplot(2,3,row*3+col+1,projection='3d',computed_zorder=False);ax.set_facecolor('#19202b');coll=Poly3DCollection(tri,facecolors='#d3dadd',shade=True,lightsource=LightSource(azdeg=35,altdeg=50),linewidths=0);ax.add_collection3d(coll)
  ax.set(xlim=(-38,38),ylim=(-62,35),zlim=(22,75));ax.set_box_aspect((76,97,53));ax.set_proj_type('ortho');ax.view_init(elev=28,azim=az);ax.set_axis_off();ax.set_title(title+f' · vista {row+1}',color='white',pad=0)
fig.subplots_adjust(wspace=0,hspace=0,top=.94,bottom=.05);fig.suptitle('Fechamento local de perfurações — mesmas câmeras e iluminação',color='white',fontsize=18);fig.text(.5,.02,'Apenas reconstrução geométrica aproximada. Inspecione espaços e detalhes antes de imprimir.',ha='center',color='white');fig.savefig(out/'comparacao.png',dpi=145,facecolor=fig.get_facecolor());print('Comparação salva',flush=True)
