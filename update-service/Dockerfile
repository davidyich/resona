FROM node:24-trixie-slim
WORKDIR /app
RUN mkdir -p /data && chown node:node /data
COPY server.mjs ./
ENV HOST=0.0.0.0 PORT=8787 RESONA_STATS_DB=/data/updates.sqlite
USER node
EXPOSE 8787
CMD ["node", "server.mjs"]
