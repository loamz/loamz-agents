<#-- Keycloak leaves this file for themes to fill. Ours shows the address people expect, /login, in place of Keycloak's long one.
     Only the address bar changes. Opened again, /login leads back to the app, which starts the sign-in anew: the app itself
     when it shares this host, and otherwise the reverse proxy, which is told the app by its client_id. -->
<#macro content>
  <#if client?? && client.baseUrl?has_content>
    <script type="module">
      <#outputformat "JavaScript">
      const app = new URL(${client.baseUrl?c}, location.href);
      const shared = app.origin === location.origin;
      history.replaceState(history.state, "", shared ? "/login" : "/login?client_id=" + encodeURIComponent(${client.clientId?c}));
      </#outputformat>
    </script>
  </#if>
</#macro>
