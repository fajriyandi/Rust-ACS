import { esc } from '../../../core/utils.js';
import { icon } from '../../../core/icons.js';
import { t } from '../../../core/i18n.js';

function targetOptions(profiles, selected) {
  const target = selected || 'online';
  return `
    <option value="online" ${target === 'online' ? 'selected' : ''}>${t('Hanya ONT online (< 10 menit)')}</option>
    <option value="all" ${target === 'all' ? 'selected' : ''}>${t('Semua ONT terdaftar (online + offline)')}</option>
    ${profiles.map((profile) => `
      <option value="${esc(profile.id)}" ${target === profile.id ? 'selected' : ''}>${t('Khusus vendor: {name}', { name: esc(profile.name) })}</option>`).join('')}`;
}

export function renderBulkRemoteAccessSection(settings, profiles) {
  const enabled = settings.bulk_wan_access_enabled === 'true';
  const action = settings.bulk_wan_access_action === 'disable' ? 'disable' : 'enable';
  const target = settings.bulk_wan_access_target || 'online';

  return `
    <section class="panel settings-span-6">
      <div class="panel-head">
        <div>
          <h2>${t('Remote access modem via WAN')}</h2>
          <p>${t('Aktifkan/nonaktifkan akses web GUI modem dari WAN untuk ZTE (ServiceControl/AclServices), Huawei (HTTPWanEnable), dan FiberHome (X_FH_Remoteweblogin/webloginenable). Tenda/TDTC aktif default dan hanya diubah kredensialnya di panel akun.')}</p>
        </div>
        <span class="tag ${enabled ? 'tag-on' : 'tag-warn'}" id="waStatusTag">
          ${enabled ? t('Aktif') : t('Nonaktif')}
        </span>
      </div>

      <div class="panel-body">
        <div class="form-grid mb-12">
          <div class="field">
            <label for="s_wa_enabled">${t('Status fitur')}</label>
            <select id="s_wa_enabled" data-change="toggle-bulk-wa-state">
              <option value="false" ${!enabled ? 'selected' : ''}>${t('Nonaktif (terkunci aman)')}</option>
              <option value="true" ${enabled ? 'selected' : ''}>${t('Aktif - siap dijalankan')}</option>
            </select>
          </div>
          <div class="field">
            <label for="s_wa_action">${t('Aksi remote access')}</label>
            <select id="s_wa_action">
              <option value="enable" ${action === 'enable' ? 'selected' : ''}>${t('Aktifkan HTTP/HTTPS dari WAN')}</option>
              <option value="disable" ${action === 'disable' ? 'selected' : ''}>${t('Nonaktifkan HTTP/HTTPS dari WAN')}</option>
            </select>
          </div>
          <div class="field">
            <label for="s_wa_target">${t('Target perangkat ONU')}</label>
            <select id="s_wa_target">${targetOptions(profiles, target)}</select>
          </div>
        </div>

        <p class="field-hint">
          ${t('Peringatan keamanan: membuka web GUI modem ke WAN berisiko. Gunakan password admin yang kuat dan nonaktifkan kembali jika tidak diperlukan.')}
        </p>

        <div class="settings-actions-row">
          <div class="settings-options">
            <label class="checkbox-row">
              <input type="checkbox" id="s_wa_summon" checked>
              <span>${t('Langsung <strong>Summon</strong> ONT online di background')}</span>
            </label>
          </div>
          <div class="row-wrap">
            <button type="button" class="btn btn-ghost btn-sm" data-action="save-settings">
              ${icon('save', 'icon-sm')} ${t('Simpan')}
            </button>
            <button
              type="button"
              class="btn btn-sm"
              id="btnRunBulkWa"
              data-action="run-bulk-wa"
              ${enabled ? '' : 'disabled'}>
              ${icon('globe', 'icon-sm')} ${t('Jalankan massal')}
            </button>
          </div>
        </div>
        <div id="bulkWaResult" class="result-text"></div>
      </div>
    </section>`;
}
