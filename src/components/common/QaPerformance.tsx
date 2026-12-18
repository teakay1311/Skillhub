import React,{useEffect,useState} from 'react';
import {qaMetrics,qaSubscribe} from '../../services/qaPerformance';
export const QaPerformance:React.FC=()=>{
  const [,render]=useState(0);useEffect(()=>qaSubscribe(()=>render(n=>n+1)),[]);
  if(import.meta.env.VITE_SKILLHUB_QA!=='1')return null;
  return <pre aria-label="QA performance" style={{position:'fixed',bottom:4,right:4,zIndex:20000,fontSize:11,padding:6,background:'#fff',color:'#111',pointerEvents:'none'}}>{qaMetrics()}</pre>;
};
