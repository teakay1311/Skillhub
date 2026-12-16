export function clone<T>(x: T): T {
  return JSON.parse(JSON.stringify(x));
}

export function norm(x: unknown): string {
  return String(x ?? '')
    .normalize('NFC')
    .trim()
    .toLocaleLowerCase('vi');
}

export function generateUUID(): string {
  if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
    return crypto.randomUUID();
  }
  const bytes = new Uint8Array(16);
  if (typeof crypto !== 'undefined' && typeof crypto.getRandomValues === 'function') {
    crypto.getRandomValues(bytes);
  } else {
    for (let i = 0; i < 16; i++) bytes[i] = Math.floor(Math.random() * 256);
  }
  return Array.from(bytes, (x) => x.toString(16).padStart(2, '0')).join('');
}

export function cloudPath(raw: unknown): string | null {
  const x = String(raw || '')
    .trim()
    .replaceAll('\\', '/');
  if (!x) return '';
  if (x === '~') return x;
  if (
    !/^(~\/|\/|[A-Za-z]:\/)/.test(x) ||
    x.split('/').includes('..') ||
    /[\x00-\x1f]/.test(x)
  ) {
    return null;
  }
  return (
    x
      .replace(/\/{2,}/g, '/')
      .replace(/\/\.(?=\/|$)/g, '')
      .replace(/\/$/, '') || '/'
  );
}

export function scanPath(p: unknown): string {
  return cloudPath(String(p || '')) || String(p || '').replace(/\/+$/, '');
}

export function validateMD(t: string): string {
  const m = t.match(/^\uFEFF?---\r?\n([\s\S]*?)\r?\n---(?:\r?\n|$)/);
  if (!m) return 'Thiếu YAML frontmatter mở và đóng bằng ---.';

  const vals: Record<string, string> = Object.create(null);
  const lines = m[1].split(/\r?\n/);
  for (let i = 0; i < lines.length; i++) {
    const l = lines[i];
    if (!l.trim() || l.trim().startsWith('#')) continue;
    const x = l.match(/^([a-zA-Z][\w-]*):\s*(.*?)\s*$/);
    if (!x) return 'Bản mẫu chỉ hỗ trợ YAML dạng key: value một dòng.';
    if (x[1] in vals) return 'Trường YAML trùng: ' + x[1];
    const value = x[2];
    if (/^[|>][-+]?$/.test(value)) {
      const block: string[] = [];
      while (i + 1 < lines.length && /^(\s|$)/.test(lines[i + 1])) block.push(lines[++i].trim());
      vals[x[1]] = block.join(value.startsWith('>') ? ' ' : '\n').trim();
      continue;
    }
    if (
      /^[\[\]{},&*!>|]/.test(value) ||
      (/["']/.test(value[0] || '') && value.at(-1) !== value[0]) ||
      (!/^["']/.test(value) && /:\s/.test(value))
    ) {
      return 'Giá trị YAML không hợp lệ hoặc chưa được hỗ trợ: ' + x[1];
    }
    vals[x[1]] = value.replace(/^(["'])(.*)\1$/, '$2');
  }

  if (!/^[a-z0-9]+(?:-[a-z0-9]+)*$/.test(vals.name || '') || vals.name.length > 64) {
    return 'name phải dài 1–64 ký tự, chữ thường, số và dấu gạch ngang.';
  }
  if (
    !vals.description ||
    vals.description.length > 1024 ||
    /^(null|true|false|~)$/i.test(vals.description)
  ) {
    return 'description cần là chuỗi không rỗng, tối đa 1024 ký tự.';
  }
  return '';
}

export function mpRepoUrl(raw: string): { repo: string; parts: string[] } | null {
  try {
    if (
      raw.includes('\\') ||
      raw.includes('%') ||
      raw.split('/').some((x) => x === '.' || x === '..')
    )
      return null;
    const u = new URL(raw.trim());
    if (
      u.protocol !== 'https:' ||
      u.hostname !== 'github.com' ||
      u.port ||
      u.username ||
      u.password ||
      u.search ||
      u.hash
    ) {
      return null;
    }
    const a = u.pathname.split('/').filter(Boolean);
    if (
      a.length < 2 ||
      !a[1].replace(/\.git$/, '') ||
      !a.slice(0, 2).every((v) => /^[A-Za-z0-9_.-]+$/.test(v) && v !== '.' && v !== '..')
    ) {
      return null;
    }
    return {
      repo: a.slice(0, 2).join('/').replace(/\.git$/, ''),
      parts: a.slice(2),
    };
  } catch {
    return null;
  }
}

export function byteLength(str: string): number {
  return new TextEncoder().encode(str).length;
}
