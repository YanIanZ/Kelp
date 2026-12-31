const fs=require('fs');const html=fs.readFileSync(process.argv[2],'utf8');const js=html.match(/<script>([\s\S]*)<\/script>/)[1];
const ctx=new Proxy({},{get:(t,k)=>k==='createLinearGradient'?()=>({addColorStop(){}}):t[k]??(()=>{}),set:(t,k,v)=>(t[k]=v,true)});
const el=()=>({dataset:{},value:'X',append(){},setAttribute(){},querySelectorAll:()=>[],getContext:()=>ctx,width:1,height:1});
global.document={getElementById:el,createElement:el};global.location={search:''};global.window={};
(0,eval)('(()=>{'+js+';global.K={CONCEPTS,W,H,solid,ROCK,AIR,DOOR,EXIT,BED,LAVA,level}})()');
(()=>{const{CONCEPTS,W,H,solid,ROCK,DOOR,EXIT,BED,level}=K;
for(const[k,c]of Object.entries(CONCEPTS)){const bad={};let flat=[],rocks=[],lava=[],none=0;const no=(w,n)=>(bad[w]??=[]).push(n);
 for(let n=0;n<2000;n++){const name='W'+n,{m,top}=c.make(name);const g=(x,y)=>m.get(x,y);
  if(JSON.stringify([...m.f])!==JSON.stringify([...c.make(name).m.f]))no('not repeatable',n);
  if(g(DOOR,top[DOOR]-1)!==EXIT||g(DOOR,top[DOOR])!==BED)no('door',n);
  for(let i=-3;i<=3;i++){if(top[DOOR+i]!==top[DOOR])no('uneven at the door',n);for(let y=0;y<top[DOOR]-1;y++)if(solid(g(DOOR+i,y)))no('above the door',n)}
  for(let x=1;x<W;x++)if(Math.abs(top[x]-top[x-1])>1)no('step',n);
  let r=0,l=0;for(let y=0;y<H;y++)for(let x=0;x<W;x++){const t=g(x,y);
   if(t===ROCK){r++;for(let j=-1;j<=1;j++)for(let i=-1;i<=1;i++)if((i||j)&&g(x+i,y+j)===ROCK)no('rocks together',n)}
   if(t===K.LAVA)l++;if(t===K.LAVA&&y<top[x]+8)no('lava near the surface',n);
   if(m.w[y*W+x]){if(solid(t))no('water in a solid tile',n);for(const[i,j]of[[-1,0],[1,0],[0,1]]){const X=x+i,Y=y+j;if(m.in(X,Y)&&!solid(g(X,Y))&&!m.w[Y*W+X])no('water beside air',n)}}
   if(y>=60&&t!==BED)no('hole in the floor',n)}
  flat.push(level(top));rocks.push(r);lava.push(l)}
 const q=a=>{a.sort((x,y)=>x-y);return a[0]+'..'+a[1000]+'..'+a[1999]};
 console.log(k,'flat',q(flat),'rocks',q(rocks),'lava',q(lava),Object.fromEntries(Object.entries(bad).map(([a,b])=>[a,new Set(b).size])))}
})();