// Build-time-only QA instrumentation. Regular builds contain no overlay or collectors.
const enabled=import.meta.env.VITE_SKILLHUB_QA==='1';
let pending:{name:string;at:number}|undefined;
const samples:Record<string,number[]>={};
const listeners=new Set<()=>void>();
export function qaStart(name:string){if(enabled)pending={name,at:performance.now()};}
export function qaNativeStartup(ms?:number){if(enabled&&ms!==undefined)pending={name:'cold_native',at:performance.now()-ms};}
export function qaPaint(){
  if(!enabled||!pending)return;const metric=pending;pending=undefined;
  requestAnimationFrame(()=>requestAnimationFrame(()=>{
    const ms=performance.now()-metric.at;(samples[metric.name]??=[]).push(ms);samples[metric.name]=samples[metric.name].slice(-30);
    performance.measure(`SkillHub:${metric.name}`,{start:metric.at,end:performance.now()});for(const listener of listeners)listener();
  }));
}
export function qaSubscribe(listener:()=>void){listeners.add(listener);return()=>{listeners.delete(listener);};}
export function qaMetrics(){return Object.entries(samples).map(([name,values])=>{const sorted=[...values].sort((a,b)=>a-b);return `${name}: n=${values.length}, p95=${sorted[Math.ceil(sorted.length*.95)-1].toFixed(1)}ms`;}).join('\n');}
