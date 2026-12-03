<script setup lang="ts">
import { t } from '@/i18n';
import { appConfig } from '@/config';
/** The decorative half of the sign-in page; `siteName` is the localized setting or empty. */
defineProps<{ siteName: string }>();
</script>
<template>
  <section class="flare-scene" :aria-label="t('login.workspaceLabel')">
    <header class="flare-brand">
      <svg viewBox="0 0 32 36" aria-hidden="true">
        <path d="M8 3H29L25 10H13L10 16H23L19 23H7L2 33H-2Z" fill="currentColor" /></svg
      ><span
        >{{ siteName || appConfig.name
        }}<span class="brand-caption">{{ appConfig.subtitle }}</span></span
      >
    </header>
    <div class="flare-art" aria-hidden="true">
      <svg viewBox="0 0 800 650" class="light-field">
        <defs>
          <linearGradient id="glass" x1="0" y1="0" x2="1" y2="1">
            <stop stop-color="#e9f4ff" stop-opacity=".8" />
            <stop offset=".48" stop-color="#82e7f4" stop-opacity=".12" />
            <stop offset="1" stop-color="#4b7cff" stop-opacity=".65" />
          </linearGradient>
          <linearGradient id="edge">
            <stop stop-color="#82e7f4" stop-opacity=".08" />
            <stop offset=".6" stop-color="#e9f4ff" />
            <stop offset="1" stop-color="#4b7cff" stop-opacity=".05" />
          </linearGradient>
          <radialGradient id="halo">
            <stop stop-color="#4b7cff" stop-opacity=".27" />
            <stop offset="1" stop-color="#4b7cff" stop-opacity="0" />
          </radialGradient>
          <filter id="bloom"><feGaussianBlur stdDeviation="5" /></filter>
        </defs>
        <ellipse cx="412" cy="323" rx="325" ry="250" fill="url(#halo)" />
        <g fill="none" stroke="#82e7f4" stroke-opacity=".13">
          <ellipse cx="400" cy="342" rx="284" ry="109" transform="rotate(-28 400 342)" />
          <ellipse
            cx="400"
            cy="342"
            rx="324"
            ry="150"
            transform="rotate(-28 400 342)"
            stroke-dasharray="2 10"
          />
        </g>
        <g class="beam" fill="none" stroke="url(#edge)">
          <path d="M0 504L373 306L796 102" stroke-width="3" filter="url(#bloom)" />
          <path d="M0 504L373 306L796 102" />
          <path d="M399 326L800 236" stroke-opacity=".6" />
          <path d="M388 340L773 442" stroke-opacity=".35" />
          <path d="M382 352L689 582" stroke-opacity=".25" />
        </g>
        <g class="prism">
          <path
            d="M331 175L540 175L510 232L383 232L353 288L476 288L446 346L321 346L258 465L198 465Z"
            fill="url(#glass)"
            stroke="#82e7f4"
            stroke-opacity=".75"
          />
          <path
            d="M331 175L352 152H561L540 175M540 175L561 152L531 209L510 232M476 288L497 265L467 323L446 346M258 465L279 442L342 323"
            fill="none"
            stroke="#e9f4ff"
            stroke-opacity=".4"
          />
          <path d="M198 465L220 442L352 152" fill="none" stroke="#4b7cff" />
          <path d="M353 288L374 265H497" fill="none" stroke="#82e7f4" stroke-opacity=".4" />
        </g>
        <circle cx="375" cy="310" r="7" fill="#82e7f4" filter="url(#bloom)" />
        <circle cx="375" cy="310" r="2" fill="#e9f4ff" />
      </svg>
      <span class="art-caption">ONE WORKSPACE. CLEAR FOCUS.</span>
    </div>
    <div class="flare-story">
      <p class="eyebrow">{{ appConfig.subtitle }} · {{ t('login.workspaceBadge') }}</p>
      <h1>
        {{ t('login.headlineLead') }}<br />{{ t('login.headlineFocus')
        }}<span>{{ t('login.period') }}</span>
      </h1>
      <p class="story-copy">{{ t('login.welcomeLead') }}<br />{{ t('login.welcomeDetail') }}</p>
    </div>
    <footer class="scene-footer">
      <span>{{ siteName || t('login.workspace') }}</span
      ><i></i><span>{{ t('login.permissions') }}</span
      ><i></i><span>{{ t('login.audit') }}</span>
    </footer>
  </section>
</template>
<style scoped src="@/components/auth/login.css"></style>
