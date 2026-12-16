import React from 'react';

function isTauriRuntime(): boolean {
  return (
    typeof window !== 'undefined' &&
    Boolean((window as unknown as Record<string, unknown>).__TAURI_INTERNALS__)
  );
}

export const HeaderBar: React.FC = () => {
  const nativeTitleBar = isTauriRuntime();

  return (
    <header data-tauri-drag-region="">
      {!nativeTitleBar ? (
        <div className="lights" aria-hidden="true">
          <i style={{ background: '#ed6a5e' }} />
          <i style={{ background: '#f4bf4f' }} />
          <i style={{ background: '#62c554' }} />
        </div>
      ) : null}
      Skill Manager
    </header>
  );
};
