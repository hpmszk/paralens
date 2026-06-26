(function () {
  'use strict';

  const TAB_IDS = ['overview', 'activity', 'protocols', 'flows', 'episodes', 'analysis'];
  const TAB_KEYS = { '1': 0, '2': 1, '3': 2, '4': 3, '5': 4, '6': 5 };

  function applyChartDefaults() {
    if (typeof Chart === 'undefined') return;
    Chart.defaults.color = '#8A8A8A';
    Chart.defaults.borderColor = 'rgba(138,138,138,0.12)';
    Chart.defaults.font.family = "'Inter', -apple-system, sans-serif";
    Chart.defaults.plugins.legend.labels.boxWidth = 10;
    Chart.defaults.plugins.legend.labels.padding = 12;
    Chart.defaults.plugins.tooltip.backgroundColor = '#1A1A1A';
    Chart.defaults.plugins.tooltip.borderColor = 'rgba(255,255,255,0.08)';
    Chart.defaults.plugins.tooltip.borderWidth = 1;
    Chart.defaults.plugins.tooltip.titleColor = '#FFFFFF';
    Chart.defaults.plugins.tooltip.bodyColor = '#8A8A8A';
    Chart.defaults.plugins.tooltip.padding = 10;
    Chart.defaults.plugins.tooltip.cornerRadius = 8;
  }

  function resizeChartsIn(panel) {
    if (typeof Chart === 'undefined') return;
    panel.querySelectorAll('canvas').forEach(function (canvas) {
      const chart = Chart.getChart(canvas);
      if (chart) chart.resize();
    });
  }

  function setActiveTab(id) {
    const tabs = document.querySelectorAll('.pl-tab');
    const panels = document.querySelectorAll('.pl-tab-panel');
    let found = false;

    tabs.forEach(function (tab) {
      const active = tab.dataset.tab === id;
      tab.classList.toggle('active', active);
      tab.setAttribute('aria-selected', active ? 'true' : 'false');
    });

    panels.forEach(function (panel) {
      const active = panel.dataset.tab === id;
      panel.classList.toggle('active', active);
      if (active) {
        found = true;
        requestAnimationFrame(function () { resizeChartsIn(panel); });
      }
    });

    if (found && history.replaceState) {
      history.replaceState(null, '', '#' + id);
    }
  }

  function initTabs() {
    const tabs = document.querySelectorAll('.pl-tab');
    if (!tabs.length) return;

    tabs.forEach(function (tab) {
      tab.addEventListener('click', function () {
        setActiveTab(tab.dataset.tab);
      });
    });

    document.addEventListener('keydown', function (e) {
      if (e.target.matches('input, textarea, select')) return;

      if (TAB_KEYS[e.key] !== undefined) {
        setActiveTab(TAB_IDS[TAB_KEYS[e.key]]);
        return;
      }

      const current = document.querySelector('.pl-tab.active');
      if (!current) return;
      const idx = TAB_IDS.indexOf(current.dataset.tab);
      if (e.key === 'ArrowRight' && idx < TAB_IDS.length - 1) {
        setActiveTab(TAB_IDS[idx + 1]);
      } else if (e.key === 'ArrowLeft' && idx > 0) {
        setActiveTab(TAB_IDS[idx - 1]);
      }
    });

    const hash = location.hash.replace('#', '');
    const initial = TAB_IDS.includes(hash) ? hash : 'overview';
    setActiveTab(initial);
  }

  function init() {
    applyChartDefaults();
    initTabs();
    window.addEventListener('resize', function () {
      const active = document.querySelector('.pl-tab-panel.active');
      if (active) resizeChartsIn(active);
    });
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', init);
  } else {
    init();
  }

  window.plDashboard = {
    setTab: setActiveTab,
    colors: {
      purple: '#8A5CF5',
      purpleDim: '#6B4CC9',
      lime: '#D1F366',
      danger: '#F0746A',
      warning: '#F5A623',
      neutral: '#6B7280',
      grid: 'rgba(138,138,138,0.12)',
      muted: '#8A8A8A',
    },
    chartScales: function () {
      return {
        x: {
          grid: { display: false },
          ticks: { color: '#8A8A8A', font: { size: 10 } },
          border: { display: false },
        },
        y: {
          grid: { color: 'rgba(138,138,138,0.12)' },
          ticks: { color: '#8A8A8A', font: { size: 10 } },
          border: { display: false },
        },
      };
    },
  };
})();
