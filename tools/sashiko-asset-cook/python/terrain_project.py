"""Publish the active revision with only reachable objects and reviewed shaders."""
import argparse
import json
import shutil
import subprocess
import sys
from pathlib import Path
import terrain_pack as pack

sys.path.insert(0,str(pack.ROOT/'tools/sashiko-cli/python'))
from desktop_package import shaders, shader_files


def publish(project, args):
    out=args.output.resolve()/'game'
    # Use ordinary graph steps for the large independently reusable products.
    # The input view contains the current source, never unrelated undo revisions.
    work=project/'.sashiko'
    materials=project/'materials'
    assets=work/'assets'
    if args.packs:
        pack.install(args.packs,materials)
    if materials.exists():
        pack.cook(materials,assets)
    else:
        fallback(assets)
    shaders(assets,'terrain')
    exe=pack.ROOT/'target/release/terrain-lab.exe'
    subprocess.run(['cargo','build','--release','--quiet','--locked','-p','terrain-lab'],
                   cwd=pack.ROOT,check=True)
    cmd=[exe,'--workspace',work/'terrain','--source',project/'terrain.json','review']
    subprocess.run(cmd+['palette',assets/'palette.json'],cwd=pack.ROOT,check=True)
    base=pack.load(work/'terrain/review.json')['base']
    if not __import__('re').fullmatch('[0-9a-f]{64}',base):
        raise ValueError('invalid active source')
    graph=work/'graph'
    graph.mkdir(exist_ok=True,parents=True)
    shutil.copyfile(work/'terrain/sources'/base,graph/'source.json')
    shutil.copyfile(exe,graph/'terrain-lab.exe')
    shutil.copyfile(Path(__file__).with_name('terrain_step.py'),graph/'step.py')
    for n in ['soil','soil_n','gravel','gravel_n','relief','sward','sward_relief','stone']:
        stage(assets,graph/'ground',n+'.rgba')
    for name in pack.SKY+['palette.json']:
        stage(assets,graph/'ground',name)
    for name in shader_files(assets,'terrain'):
        stage(assets,graph,name)
    config=project/'sashiko-assets.toml'
    if not config.exists():
        config=pack.ROOT/'examples/terrain-walk/sashiko-assets.toml'
    import tempfile
    with tempfile.TemporaryDirectory(dir=work) as temp:
        export=Path(temp)/'export'
        subprocess.run(['cargo','run','--release','--quiet','--locked','-p','sashiko-asset-cook',
                        '--','export','--project',config,'--local','--target','play','--output',export],
                       cwd=pack.ROOT,check=True)
        out.mkdir(exist_ok=True,parents=True)
        emit(export/'terrain',export,out)


def stage(root, dest, name):
    path=dest/name
    path.parent.mkdir(exist_ok=True,parents=True)
    if not path.exists() or pack.sha(path)!=pack.sha(root/name):
        shutil.copyfile(root/name,path)


def emit(world,assets,out):
    rev=pack.load(world/'terrain.json')
    catalog=pack.load(world/'revisions'/rev)
    resources=catalog['resources']
    blobs=catalog['pages']+resources['detail']+(resources['water'] or [])+list(resources['maps'].values())
    files=['terrain.json','revisions/'+rev]+['objects/'+ref['hash'] for ref in blobs]
    for name in files:
        path=out/'terrain'/name
        path.parent.mkdir(exist_ok=True,parents=True)
        shutil.copyfile(world/name,path)
    stages=list(shader_files(assets,'terrain'))
    for name in stages:
        dest=out/name
        dest.parent.mkdir(exist_ok=True,parents=True)
        shutil.copyfile(assets/name,dest)
    pack.replace(out/'package.json',dict(version=1,mount='assets',files=stages+['terrain/'+n for n in files]))


def fallback(root):
    # No scans, packs, network or vegetation inputs required.
    import struct
    root.mkdir(exist_ok=True,parents=True)
    def write(name,n,pixel):
        with (root/(name+'.rgba')).open('wb') as f:
            f.write(struct.pack('<III',n,n,n.bit_length()))
            while n:
                f.write(bytes(pixel)*n*n)
                n//=2
    for name,pixel in [('soil',[113,88,67,255]),('gravel',[94,86,77,255]),
                       ('soil_n',[128,128,255,255]),('gravel_n',[128,128,255,255]),
                       ('relief',[196,185,220,119]),('stone',[96,90,85,255])]:
        write(name,1024 if name=='stone' else 2048,pixel)
    for name,pixel in [('sward',[89,101,63,180]),('sward_relief',[128,128,128,255])]:
        with (root/(name+'.rgba')).open('wb') as f:
            f.write(struct.pack('<III',6144,4096,7))
            for i in range(7):
                f.write(bytes(pixel)*((6144>>i)*(4096>>i)))
    for name,n in [('brdf',128*128),('specular',sum((256>>i)*(128>>i) for i in range(5))),
                   ('irradiance',64*32)]:
        (root/(name+'.hdr16')).write_bytes(struct.pack('<4e',.25,.25,.25,1)*n)
    pack.replace(root/'palette.json',pack.load(pack.PRESET))


def main(project):
    parser=argparse.ArgumentParser()
    parser.add_argument('output',type=Path)
    parser.add_argument('--packs',type=Path)
    publish(project,parser.parse_args())
