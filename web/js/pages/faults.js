import { api } from '../core/api.js';
import { icon } from '../core/icons.js';
import { formatDateTime, t } from '../core/i18n.js';
import { renderPagination } from '../core/pagination.js';
import { state } from '../core/state.js';
import { esc } from '../core/utils.js';

function decodeXmlEntities(value) {
  return String(value || '')
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&quot;/g, '"')
    .replace(/&apos;/g, "'")
    .replace(/&amp;/g, '&');
}

function tagContent(xml, tag) {
  const match = new RegExp(`<${tag}\\b[^>]*>([\\s\\S]*?)<\\/${tag}>`, 'i').exec(xml || '');
  if (!match) return '';
  return decodeXmlEntities(match[1].replace(/<[^>]+>/g, '')).trim();
}

function parseFaultContext(detail) {
  const raw = String(detail || '');
  const re = /<!--\s*rust-acs-context\s*([\s\S]*?)-->/i;
  const match = re.exec(raw);
  if (!match) return { context: null, detail: raw };
  let context = null;
  try {
    context = JSON.parse(match[1].trim());
  } catch (_) {}
  return { context, detail: raw.replace(re, '').trim() };
}

function parseFaultDetail(detail) {
  const xml = String(detail || '');
  const entries = [];
  const blockRe = /<SetParameterValuesFault\b[^>]*>([\s\S]*?)<\/SetParameterValuesFault>/gi;
  let match;
  while ((match = blockRe.exec(xml))) {
    const block = match[1];
    const name = tagContent(block, 'ParameterName');
    const code = tagContent(block, 'FaultCode');
    const message = tagContent(block, 'FaultString');
    if (name || code || message) entries.push({ name, code, message });
  }
  return entries;
}

function renderFaultParams(entries) {
  if (!entries.length) return '';
  const seen = new Set();
  const rows = [];
  for (const entry of entries) {
    const name = (entry.name || '').trim();
    const key = `${name}|${entry.code}|${entry.message}`;
    if (seen.has(key)) continue;
    seen.add(key);
    const label = name || t('ParameterName kosong (perangkat tidak menyebutkan nama parameter)');
    rows.push(`
      <div class="fault-param">
        <code>${esc(label)}</code>
        ${entry.code ? `<span class="tag tag-off">${esc(entry.code)}</span>` : ''}
        ${entry.message ? `<span class="muted fs-115">${esc(entry.message)}</span>` : ''}
      </div>`);
  }
  return `<div class="fault-param-list">${rows.join('')}</div>`;
}

function renderFaultContext(context, entries) {
  if (!context || typeof context !== 'object') return '';
  const attempted = Array.isArray(context.attempted_params) ? context.attempted_params : [];
  const deviceFaults = Array.isArray(context.device_faults) ? context.device_faults : [];
  const paths = Array.isArray(context.paths) ? context.paths.map(String).filter(Boolean) : [];
  const remaining = Array.isArray(context.remaining_params)
    ? context.remaining_params.map(String).filter(Boolean)
    : [];
  const learned = Array.isArray(context.learned_unsupported)
    ? context.learned_unsupported.map(String).filter(Boolean)
    : [];
  const failedByName = new Map();
  for (const item of [...deviceFaults, ...entries]) {
    const name = String(item?.name || '').trim();
    if (name) failedByName.set(name, item);
  }
  const head = [];
  if (context.task_type) head.push(`<span class="tag">${esc(context.task_type)}</span>`);
  if (context.task_id) head.push(`<code class="muted fs-115">${esc(context.task_id)}</code>`);
  const parts = [];
  if (head.length) {
    parts.push(`
      <div class="fault-context-head">
        <span class="muted fs-115">${esc(t('Konteks task ACS'))}</span>
        ${head.join('')}
      </div>`);
  }
  if (attempted.length) {
    const rows = attempted.map((item) => {
      const name = String(item?.name || '').trim();
      const hasValue = item && Object.prototype.hasOwnProperty.call(item, 'value')
        && item.value !== null && item.value !== undefined;
      const value = hasValue ? String(item.value) : '';
      const failed = failedByName.get(name);
      return `
        <div class="fault-param">
          <code>${esc(name || '-')}</code>
          ${value !== '' ? `<span class="fault-param-value">= ${esc(value)}</span>` : ''}
          ${failed?.code ? `<span class="tag tag-off">${esc(failed.code)}</span>` : ''}
        </div>`;
    }).join('');
    parts.push(`<div class="fault-context-label">${esc(t('Parameter yang dikirim ACS ({count})', { count: attempted.length }))}</div>`);
    parts.push(`<div class="fault-param-list">${rows}</div>`);
    if (!entries.length && !deviceFaults.length) {
      parts.push(`<div class="fault-context-note">${esc(t('Perangkat menolak seluruh operasi tanpa menyebut parameter tertentu. Daftar di atas adalah parameter yang dikirim ACS.'))}</div>`);
    }
  }
  if (paths.length) {
    parts.push(`<div class="fault-context-label">${esc(t('Path task ({count})', { count: paths.length }))}</div>`);
    parts.push(`<div class="fault-param-list">${paths.map((path) => `<div class="fault-param"><code>${esc(path)}</code></div>`).join('')}</div>`);
  }
  if (learned.length) {
    parts.push(`<div class="fault-context-note">${esc(t('Tidak dikirim ulang (ditandai tidak didukung): {names}', { names: learned.join(', ') }))}</div>`);
  }
  if (context.retry_scheduled) {
    const note = remaining.length
      ? t('Sisa {count} parameter dijadwalkan ulang otomatis: {names}', { count: remaining.length, names: remaining.join(', ') })
      : t('Sisa parameter dijadwalkan ulang otomatis.');
    parts.push(`<div class="fault-context-note">${esc(note)}</div>`);
  }
  if (!parts.length) return '';
  return `<div class="fault-context">${parts.join('')}</div>`;
}

function renderFaultDetail(detail, hasParams) {
  const raw = String(detail || '').trim();
  if (!raw) return '';
  const pretty = raw.includes('<')
    ? raw.replace(/\r\n/g, '\n').replace(/>\s*</g, '>\n<')
    : raw;
  const summary = hasParams ? t('Lihat detail fault XML') : t('Lihat detail');
  return `<details class="fault-detail"><summary>${summary}</summary><pre>${esc(pretty)}</pre></details>`;
}

export async function renderFaults(view, context = {}) {
  const params = new URLSearchParams({
    page: String(state.faultPage),
    limit: String(state.faultLimit),
  });
  if (state.faultDevice && state.faultDevice.trim()) params.set('device_id', state.faultDevice.trim());
  if (state.faultCode && state.faultCode.trim()) params.set('code', state.faultCode.trim());
  const pageData = await api(`/api/faults?${params.toString()}`);
  if (context.isCurrent && !context.isCurrent()) return;
  const list = pageData.items || [];
  const total = pageData.total || 0;
  state.faultPage = pageData.page || 1;

  const rows = list.map((fault) => {
    const { context, detail } = parseFaultContext(fault.detail);
    const entries = parseFaultDetail(detail);
    return `
    <tr>
      <td class="mono">${esc(formatDateTime(fault.created_at))}</td>
      <td>
        <button type="button" class="table-link mono" data-action="open-device" data-id="${esc(fault.device_id)}">
          ${esc(fault.device_id)}
        </button>
      </td>
      <td><span class="tag tag-off">${esc(fault.code)}</span></td>
      <td class="wrap">
        <div class="fault-message">
          <div>${esc(fault.message)}</div>
          ${renderFaultParams(entries)}
          ${renderFaultContext(context, entries)}
          ${renderFaultDetail(detail, entries.length > 0)}
        </div>
      </td>
    </tr>`;
  }).join('');

  const pagination = renderPagination({
    page: state.faultPage,
    totalPages: pageData.total_pages || 0,
    total,
    limit: state.faultLimit,
    action: 'set-fault-page',
    limitChange: 'set-fault-limit',
  });

  view.innerHTML = `
    <div class="page faults-page">
      <header class="page-header">
        <div class="page-header-copy">
          <h1>${t('Riwayat fault')}</h1>
          <p>${t('Catatan kegagalan CWMP yang diterima dari perangkat terdaftar, termasuk parameter yang ditolak perangkat.')}</p>
        </div>
        <div class="page-header-actions">
          <span class="page-count">${t('{count} catatan', { count: total })}</span>
          ${total > 0
            ? `<button type="button" class="btn btn-danger btn-sm" data-action="clear-faults">
                ${icon('trash', 'icon-sm')} ${t('Bersihkan riwayat')}
              </button>`
            : ''}
        </div>
      </header>

      <section class="panel">
        <div class="panel-body">
          <div class="row-wrap">
            <input
              id="faultFilterDevice"
              class="input-search"
              type="search"
              placeholder="${t('Filter Device ID / serial...')}"
              value="${esc(state.faultDevice || '')}"
              data-change="filter-faults">
            <select id="faultFilterCode" class="input-compact" data-change="filter-faults" aria-label="${t('Filter kode fault')}">
              <option value="">${t('Semua kode fault')}</option>
              ${['9001', '9002', '9003', '9004', '9005', '9006', '9007', '9008', '9010', '9800'].map((code) => `
                <option value="${code}" ${state.faultCode === code ? 'selected' : ''}>${code}</option>`).join('')}
            </select>
            <button type="button" class="btn btn-ghost btn-sm" data-action="reset-fault-filters">
              ${t('Reset filter')}
            </button>
          </div>
        </div>
      </section>

      <section class="panel panel-flush">
        ${total === 0
          ? `<p class="empty-state good">${t('Tidak ada fault tercatat.')}</p>`
          : `<div class="table-wrap">
              <table>
                <thead>
                  <tr>
                    <th>${t('Waktu')}</th>
                    <th>${t('Device')}</th>
                    <th>${t('Code')}</th>
                    <th>${t('Message / parameter')}</th>
                  </tr>
                </thead>
                <tbody>${rows}</tbody>
              </table>
            </div>
            ${pagination}`}
      </section>
    </div>`;
}
