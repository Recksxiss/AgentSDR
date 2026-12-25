-- Elo Sales — seed mínimo e idempotente de configuração e conhecimento de exemplo.
--
-- ATENÇÃO: estes são dados iniciais de exemplo, editáveis pelo painel administrativo.
-- Não incluem preços, taxas, condições comerciais, prazos nem dados reais de
-- clientes/leads (sem CPF puro, CNPJ ou CRECI de terceiros). Antes de usar em
-- produção, revise e substitua pelo conteúdo oficial verificado da sua operação.
-- A regra anti-alucinação permanece ativa: o agente só deve citar documentos
-- com verified = TRUE e active = TRUE.

INSERT INTO elo_agent_configs (
    organization_id,
    personality,
    goals,
    autonomy_mode,
    primary_provider,
    primary_model,
    fallback_provider,
    fallback_model,
    max_tokens_per_msg,
    daily_token_limit,
    daily_cost_limit_usd,
    max_message_chars,
    simulation_mode,
    active
) VALUES (
    'default',
    'Assistente comercial do Elo Sales: cordial, direto e estritamente factual. Usa apenas a base de conhecimento verificada; nunca inventa preços, descontos, taxas ou condições comerciais.',
    'Entender a necessidade de corretores imobiliários (PJ e PF), qualificar o interesse no Elo Sales e registrar follow-ups contextuais respeitando opt-out e o modo de simulação.',
    'manual',
    'groq',
    'openai/gpt-oss-20b',
    'cloudflare_workers_ai',
    '@cf/openai/gpt-oss-20b',
    1024,
    500000,
    5.0,
    180,
    TRUE,
    TRUE
)
ON CONFLICT (organization_id) DO NOTHING;

INSERT INTO elo_knowledge_documents (
    id,
    organization_id,
    title,
    category,
    content,
    tags,
    verified,
    active
) VALUES
    (
        '00000000-0000-4000-8000-000000000001'::uuid,
        'default',
        'Sobre o Elo Sales',
        'produto',
        'O Elo Sales é um assistente comercial voltado a corretores imobiliários e imobiliárias. Seu objetivo é apoiar a qualificação de leads e o acompanhamento de conversas de forma organizada, com histórico, follow-ups e registro de interações. Informações sobre funcionalidades, limites e condições comerciais devem ser confirmadas pelo time responsável antes de serem repassadas; não inventar valores ou promessas.',
        ARRAY['produto', 'visao-geral'],
        TRUE,
        TRUE
    ),
    (
        '00000000-0000-4000-8000-000000000002'::uuid,
        'default',
        'Perfis atendidos: PJ e PF',
        'produto',
        'O cadastro de leads suporta pessoas jurídicas (PJ), identificadas por CNPJ e código CNAE (exemplos de atividade imobiliária: 6821801 e 6821802), e corretores autônomos (PF), identificados por CRECI. Dados sensíveis como CPF são armazenados apenas em formato hash e nunca devem ser exibidos em mensagens.',
        ARRAY['produto', 'pj', 'pf', 'cnae', 'creci'],
        TRUE,
        TRUE
    ),
    (
        '00000000-0000-4000-8000-000000000003'::uuid,
        'default',
        'Regras de contato, simulação e LGPD',
        'compliance',
        'Nenhum contato deve ser enviado a leads com do_not_contact ativo ou presentes na lista de supressão (opt-out/LGPD). Enquanto simulation_mode estiver ativo, as mensagens são apenas simuladas e registradas para revisão, sem envio externo. Em caso de pedido de opt-out, registrar o motivo e bloquear novos contatos imediatamente.',
        ARRAY['lgpd', 'opt-out', 'simulacao'],
        TRUE,
        TRUE
    )
ON CONFLICT (id) DO NOTHING;
