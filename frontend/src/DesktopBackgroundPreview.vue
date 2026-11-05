<script setup lang="ts">
import { t } from './i18n'
import brand from './assets/brand.svg'
</script>

<template>
  <!-- A passive miniature of the desktop overview; no runtime polling or actions. -->
  <div class="photo-desktop-preview">
    <header class="photo-desktop-topbar"><strong><img :src="brand" alt=""/>Clash Studio</strong><span>↓ 128 KB/s　↑ 32 KB/s　 —　□　×</span></header>
    <main class="photo-desktop-main">
      <div class="photo-desktop-heading"><strong>{{ t('概览') }}</strong><span>{{ t('刷新') }}　＋ {{ t('导入订阅') }}</span></div>
      <div class="photo-desktop-columns">
        <div class="photo-desktop-column">
          <section><strong>{{ t('内核与接管') }}</strong><div class="photo-desktop-modes"><span class="selected">{{ t('规则') }}</span><span>{{ t('全局') }}</span><span>{{ t('直连') }}</span></div><span class="photo-desktop-action">{{ t('启动内核') }}</span></section>
          <section><strong>{{ t('实时速率') }}</strong><div class="photo-desktop-readings"><span>{{ t('下载速率') }}<b>128 KB/s</b></span><span>{{ t('上传速率') }}<b>32 KB/s</b></span><span>{{ t('活跃连接') }}<b>3</b></span></div><div class="photo-desktop-total">{{ t('本次连接累计') }}　27.5 MB</div><small>▸ {{ t('流量详情与趋势') }}</small></section>
          <section><strong>{{ t('当前配置') }}</strong><p>Studio · {{ t('订阅') }}</p><div class="photo-desktop-usage"><i/></div><small>32.0 GB / 200.0 GB</small></section>
        </div>
        <div class="photo-desktop-column">
          <section><strong>{{ t('方案选择') }}</strong><p>{{ t('方案') }}　Studio</p><p>{{ t('策略组') }}　{{ t('自动选择') }}</p><p>{{ t('节点') }}　{{ t('自动选择') }}</p></section>
          <section><strong>{{ t('网络出口') }}</strong><p>IP　192.0.2.24</p><small>{{ t('地址') }}　{{ t('未获取') }}</small></section>
          <section><strong>{{ t('已启用模块') }}</strong><p>{{ t('模块分流') }}　 →</p></section>
          <section class="photo-desktop-memory"><strong>{{ t('内存占用') }}</strong><span>184.6 MB</span></section>
        </div>
      </div>
    </main>
    <nav class="photo-desktop-dock" aria-hidden="true"><span v-for="(label,index) in ['概览','订阅','模块分流','代理','连接','配置工作台','设置与日志']" :key="label" :class="{selected:index===0}">{{ t(label) }}</span></nav>
  </div>
</template>

<style scoped>
.photo-desktop-preview{position:absolute;inset:0;container-type:inline-size;font-size:clamp(6px,1.5cqw,8px);line-height:1.25;color:var(--photo-text);pointer-events:none}
.photo-desktop-topbar{display:flex;justify-content:space-between;align-items:center;gap:8px;height:8%;min-height:22px;padding:0 2%;background:color-mix(in srgb,var(--photo-side) var(--photo-chrome),transparent);color:var(--photo-side-text);border-bottom:1px solid color-mix(in srgb,var(--photo-text) 12%,transparent)}
.photo-desktop-topbar strong{display:flex;align-items:center;gap:5px;white-space:nowrap}.photo-desktop-topbar img{width:14px;height:14px}.photo-desktop-topbar>span{font-size:.85em;white-space:nowrap}
.photo-desktop-main{position:absolute;inset:9% 3% 12%;overflow:hidden}
.photo-desktop-heading{display:flex;align-items:center;justify-content:space-between;margin-bottom:2%}.photo-desktop-heading>strong{font-size:1.5em}.photo-desktop-heading>span{font-size:.85em}
.photo-desktop-columns{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:2%}.photo-desktop-column{display:flex;flex-direction:column;gap:4px;min-width:0}
.photo-desktop-column section{padding:4px 8px;border:1px solid color-mix(in srgb,var(--photo-text) 12%,transparent);border-radius:7px;background:color-mix(in srgb,var(--photo-surface) var(--photo-panel),transparent);min-width:0}
.photo-desktop-column section>strong{font-size:1.1em;font-weight:600}.photo-desktop-column p{margin:4px 0 0}.photo-desktop-column small{font-size:.85em}
.photo-desktop-modes{display:flex;justify-content:space-around;gap:3px;margin:5px 0;padding:2px;border:1px solid color-mix(in srgb,var(--photo-text) 12%,transparent);border-radius:5px}.photo-desktop-modes span{flex:1;text-align:center;border-radius:3px}
.selected{color:var(--photo-accent);background:color-mix(in srgb,var(--photo-accent) 12%,transparent)}
.photo-desktop-action{display:inline-block;padding:2px 7px;border:1px solid color-mix(in srgb,var(--photo-text) 15%,transparent);border-radius:4px}
.photo-desktop-readings{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:4px;margin-top:5px}.photo-desktop-readings>span{font-size:.85em;min-width:0}.photo-desktop-readings b{display:block;white-space:nowrap;font-size:1.15em;margin-top:2px;font-variant-numeric:tabular-nums}
.photo-desktop-total{border-top:1px solid color-mix(in srgb,var(--photo-text) 12%,transparent);margin-top:5px;padding-top:3px;font-size:.85em}
.photo-desktop-usage{height:3px;background:color-mix(in srgb,var(--photo-text) 10%,transparent);margin:5px 0;border-radius:3px}.photo-desktop-usage i{display:block;width:16%;height:100%;background:var(--photo-accent)}
.photo-desktop-column .photo-desktop-memory{display:flex;align-items:center;justify-content:space-between;gap:4px}
.photo-desktop-dock{position:absolute;bottom:3%;left:50%;transform:translateX(-50%);display:flex;align-items:center;justify-content:center;gap:2px;width:max-content;max-width:96%;padding:4px;border:1px solid color-mix(in srgb,var(--photo-text) 12%,transparent);border-radius:12px;background:color-mix(in srgb,var(--photo-surface) var(--photo-panel),transparent);backdrop-filter:blur(8px);font-size:.8em;white-space:nowrap}
.photo-desktop-dock span{padding:4px 6px;border-radius:8px}
</style>
