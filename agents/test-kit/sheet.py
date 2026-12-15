from PIL import Image
import os,re,sys
d=sys.argv[1]; a=int(sys.argv[2]) if len(sys.argv)>2 else 1500
have=sorted(int(re.findall(r'\d+',f)[0]) for f in os.listdir(d) if f.endswith('.png'))
print(len(have),have[-1])
want=list(range(a,have[-1],max(1,(have[-1]-a)//12)))[:12]
fs=[min(have,key=lambda x:abs(x-w)) for w in want]; print(fs)
W=480;H=270
out=Image.new('RGB',(W*4,H*3))
for i,f in enumerate(fs): out.paste(Image.open(f'{d}/frame-{f}.png').convert('RGB').resize((W,H)),((i%4)*W,(i//4)*H))
out.save(os.path.basename(d)+'_sheet.png')
