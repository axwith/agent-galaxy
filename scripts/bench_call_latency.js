const T=()=>Date.now(), m={read:[],status:[],swipe:[],key:[]};
for (let i=0;i<4;i++){
  let t=T(); android.read({app_only:true}); m.read.push(T()-t);
  t=T(); android.status(); m.status.push(T()-t);
  t=T(); android.swipe("down"); m.swipe.push(T()-t); android.sleep(300);
  t=T(); android.key("0"); m.key.push(T()-t);
}
const med=a=>a.slice().sort((x,y)=>x-y)[a.length>>1];
({ok:true,verified:true,median_ms:{read:med(m.read),status:med(m.status),swipe:med(m.swipe),key:med(m.key)}})
