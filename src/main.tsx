import {qaStart} from './services/qaPerformance';
import React from 'react';
import ReactDOM from 'react-dom/client';
import './styles';
import { App } from './App';

if(import.meta.env.VITE_SKILLHUB_QA==='1')document.addEventListener('input',()=>qaStart('input_paint'),true);

const rootEl = document.getElementById('app');
if (!rootEl) {
  throw new Error('Root element #app not found');
}

ReactDOM.createRoot(rootEl).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
