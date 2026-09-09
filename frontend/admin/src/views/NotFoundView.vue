<template>
  <n-result
    status="404"
    title="页面不存在"
    description="页面可能已移除，或你没有访问权限。"
    style="padding: 20vh 0"
    ><template #footer
      ><n-button @click="$router.push('/')">返回工作空间</n-button></template
    ></n-result
  >
</template>
