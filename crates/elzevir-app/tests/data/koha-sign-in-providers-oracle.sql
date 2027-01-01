-- enters	campus	opac	ana@ficticia.example	yes	made	changed
-- enters	campus	staff	ana@ficticia.example	yes	not made	changed
-- enters	campus	opac	bia@aluno.ficticia.example	yes	made	changed
-- enters	campus	staff	bia@aluno.ficticia.example	yes	not made	changed
-- enters	campus	opac	caio@novo.aluno.ficticia.example	yes	made	changed
-- enters	campus	staff	caio@novo.aluno.ficticia.example	yes	not made	changed
-- enters	campus	opac	davi@fechada.example	yes	made	changed
-- enters	campus	staff	davi@fechada.example	yes	not made	changed
-- enters	campus	opac	eva@outra.example	yes	made	changed
-- enters	campus	staff	eva@outra.example	yes	not made	changed
-- finds	campus	cardnumber	Segunda
-- enters	google	opac	ana@ficticia.example	yes	not made	not changed
-- enters	google	staff	ana@ficticia.example	yes	not made	not changed
-- enters	google	opac	bia@aluno.ficticia.example	yes	not made	not changed
-- enters	google	staff	bia@aluno.ficticia.example	no	not made	not changed
-- enters	google	opac	caio@novo.aluno.ficticia.example	yes	not made	not changed
-- enters	google	staff	caio@novo.aluno.ficticia.example	no	not made	not changed
-- enters	google	opac	davi@fechada.example	no	not made	not changed
-- enters	google	staff	davi@fechada.example	no	not made	not changed
-- enters	google	opac	eva@outra.example	no	not made	not changed
-- enters	google	staff	eva@outra.example	no	not made	not changed
-- finds	google	email	Primeira
-- enters	todos	opac	ana@ficticia.example	yes	not made	not changed
-- enters	todos	staff	ana@ficticia.example	no	not made	not changed
-- enters	todos	opac	bia@aluno.ficticia.example	yes	not made	not changed
-- enters	todos	staff	bia@aluno.ficticia.example	no	not made	not changed
-- enters	todos	opac	caio@novo.aluno.ficticia.example	yes	not made	not changed
-- enters	todos	staff	caio@novo.aluno.ficticia.example	no	not made	not changed
-- enters	todos	opac	davi@fechada.example	yes	not made	not changed
-- enters	todos	staff	davi@fechada.example	no	not made	not changed
-- enters	todos	opac	eva@outra.example	yes	not made	not changed
-- enters	todos	staff	eva@outra.example	no	not made	not changed
-- finds	todos	email	Primeira
-- enters	alunos	opac	ana@ficticia.example	no	not made	not changed
-- enters	alunos	staff	ana@ficticia.example	no	not made	not changed
-- enters	alunos	opac	bia@aluno.ficticia.example	yes	not made	not changed
-- enters	alunos	staff	bia@aluno.ficticia.example	no	not made	not changed
-- enters	alunos	opac	caio@novo.aluno.ficticia.example	no	not made	not changed
-- enters	alunos	staff	caio@novo.aluno.ficticia.example	no	not made	not changed
-- enters	alunos	opac	davi@fechada.example	no	not made	not changed
-- enters	alunos	staff	davi@fechada.example	no	not made	not changed
-- enters	alunos	opac	eva@outra.example	no	not made	not changed
-- enters	alunos	staff	eva@outra.example	no	not made	not changed
-- finds	alunos	userid	Segunda
-- enters	antigo	opac	ana@ficticia.example	yes	not made	not changed
-- enters	antigo	staff	ana@ficticia.example	no	not made	not changed
-- enters	antigo	opac	bia@aluno.ficticia.example	yes	not made	not changed
-- enters	antigo	staff	bia@aluno.ficticia.example	no	not made	not changed
-- enters	antigo	opac	caio@novo.aluno.ficticia.example	yes	not made	not changed
-- enters	antigo	staff	caio@novo.aluno.ficticia.example	no	not made	not changed
-- enters	antigo	opac	davi@fechada.example	yes	not made	not changed
-- enters	antigo	staff	davi@fechada.example	no	not made	not changed
-- enters	antigo	opac	eva@outra.example	yes	not made	not changed
-- enters	antigo	staff	eva@outra.example	no	not made	not changed
-- finds	antigo	email	Primeira
-- enters	ninguem	opac	ana@ficticia.example	no	not made	not changed
-- enters	ninguem	staff	ana@ficticia.example	no	not made	not changed
-- enters	ninguem	opac	bia@aluno.ficticia.example	no	not made	not changed
-- enters	ninguem	staff	bia@aluno.ficticia.example	no	not made	not changed
-- enters	ninguem	opac	caio@novo.aluno.ficticia.example	no	not made	not changed
-- enters	ninguem	staff	caio@novo.aluno.ficticia.example	no	not made	not changed
-- enters	ninguem	opac	davi@fechada.example	no	not made	not changed
-- enters	ninguem	staff	davi@fechada.example	no	not made	not changed
-- enters	ninguem	opac	eva@outra.example	no	not made	not changed
-- enters	ninguem	staff	eva@outra.example	no	not made	not changed
-- finds	ninguem	email	Primeira
CREATE TABLE `borrowers` (`borrowernumber` int, `surname` text);
INSERT INTO `borrowers` VALUES (1,'Ficticia');
CREATE TABLE `identity_providers` (
  `identity_provider_id` int(11) NOT NULL AUTO_INCREMENT COMMENT 'unique key, used to identify the provider',
  `code` varchar(20) NOT NULL COMMENT 'Provider code',
  `description` varchar(255) NOT NULL COMMENT 'Description for the provider',
  `protocol` enum('OAuth','OIDC','LDAP','CAS') NOT NULL COMMENT 'Protocol provider speaks',
  `config` longtext NOT NULL COMMENT 'Configuration of the provider in JSON format',
  `mapping` longtext NOT NULL COMMENT 'Configuration to map provider data to Koha user',
  `matchpoint` enum('email','userid','cardnumber') NOT NULL COMMENT 'The patron attribute to be used as matchpoint',
  `icon_url` varchar(255) DEFAULT NULL COMMENT 'Provider icon URL',
  PRIMARY KEY (`identity_provider_id`),
  UNIQUE KEY `code` (`code`),
  KEY `protocol` (`protocol`)
) ENGINE=InnoDB AUTO_INCREMENT=7 DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
INSERT INTO `identity_providers` VALUES (1,'campus','Universidade Fictícia','OIDC','{\"key\":\"biblioteca\",\"well_known_url\":\"https://login.ficticia.example/realms/campus/.well-known/openid-configuration\",\"secret\":\"segredo-ficticio\"}','{\"email\":\"email\",\"userid\":\"preferred_username\",\"cardnumber\":\"numero\"}','cardnumber',NULL),(2,'google','Conta Google','OIDC','{\"secret\":\"segredo-ficticio\",\"well_known_url\":\"https://accounts.google.com/.well-known/openid-configuration\",\"key\":\"biblioteca\"}','{\"email\":\"email\",\"userid\":\"preferred_username\",\"cardnumber\":\"numero\"}','email',NULL),(3,'todos','Google de todos','OIDC','{\"key\":\"todos\",\"secret\":\"segredo-ficticio\",\"well_known_url\":\"https://accounts.google.com/.well-known/openid-configuration\"}','{\"email\":\"email\",\"userid\":\"preferred_username\",\"cardnumber\":\"numero\"}','email',NULL),(4,'alunos','Só alunos','OIDC','{\"key\":\"biblioteca\",\"well_known_url\":\"https://alunos.ficticia.example/.well-known/openid-configuration\",\"secret\":\"segredo-ficticio\"}','{\"email\":\"email\",\"userid\":\"preferred_username\",\"cardnumber\":\"numero\"}','userid',NULL),(5,'antigo','Protocolo antigo','OAuth','{\"secret\":\"segredo-ficticio\",\"authorize_url\":\"https://antigo.example/a\",\"token_url\":\"https://antigo.example/t\",\"key\":\"biblioteca\"}','{\"email\":\"email\",\"userid\":\"preferred_username\",\"cardnumber\":\"numero\"}','email',NULL),(6,'ninguem','Sem domínio','OIDC','{\"key\":\"biblioteca\",\"secret\":\"segredo-ficticio\",\"well_known_url\":\"https://ninguem.ficticia.example/.well-known/openid-configuration\"}','{\"email\":\"email\",\"userid\":\"preferred_username\",\"cardnumber\":\"numero\"}','email',NULL);
CREATE TABLE `identity_provider_domains` (
  `identity_provider_domain_id` int(11) NOT NULL AUTO_INCREMENT COMMENT 'unique key, used to identify providers domain',
  `identity_provider_id` int(11) NOT NULL COMMENT 'Reference to provider',
  `domain` varchar(100) DEFAULT NULL COMMENT 'Domain name. If null means all domains',
  `update_on_auth` tinyint(1) NOT NULL DEFAULT 0 COMMENT 'Update user data on auth login',
  `default_library_id` varchar(10) DEFAULT NULL COMMENT 'Default library to create user if auto register is enabled',
  `default_category_id` varchar(10) DEFAULT NULL COMMENT 'Default category to create user if auto register is enabled',
  `allow_opac` tinyint(1) NOT NULL DEFAULT 1 COMMENT 'Allow provider from opac interface',
  `allow_staff` tinyint(1) NOT NULL DEFAULT 0 COMMENT 'Allow provider from staff interface',
  `auto_register_opac` tinyint(1) NOT NULL DEFAULT 0 COMMENT 'Allow user auto register (OPAC)',
  `auto_register_staff` tinyint(1) NOT NULL DEFAULT 0 COMMENT 'Allow user auto register (Staff interface)',
  PRIMARY KEY (`identity_provider_domain_id`),
  UNIQUE KEY `identity_provider_id` (`identity_provider_id`,`domain`),
  KEY `domain` (`domain`),
  KEY `allow_opac` (`allow_opac`),
  KEY `allow_staff` (`allow_staff`),
  KEY `identity_provider_domain_ibfk_2` (`default_library_id`),
  KEY `identity_provider_domain_ibfk_3` (`default_category_id`),
  CONSTRAINT `identity_provider_domain_ibfk_1` FOREIGN KEY (`identity_provider_id`) REFERENCES `identity_providers` (`identity_provider_id`) ON DELETE CASCADE,
  CONSTRAINT `identity_provider_domain_ibfk_2` FOREIGN KEY (`default_library_id`) REFERENCES `branches` (`branchcode`) ON DELETE CASCADE,
  CONSTRAINT `identity_provider_domain_ibfk_3` FOREIGN KEY (`default_category_id`) REFERENCES `categories` (`categorycode`) ON DELETE CASCADE
) ENGINE=InnoDB AUTO_INCREMENT=8 DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
INSERT INTO `identity_provider_domains` VALUES (1,1,NULL,1,'FICT','FICT',1,1,1,0),(2,2,'ficticia.example',0,'FICT','FICT',1,1,0,0),(3,2,'*aluno.ficticia.example',0,'FICT','FICT',1,0,0,0),(4,2,'fechada.example',0,'FICT','FICT',0,0,0,0),(5,3,NULL,0,'FICT','FICT',1,0,0,0),(6,4,'aluno.ficticia.example',0,'FICT','FICT',1,0,0,1),(7,5,NULL,0,'FICT','FICT',1,0,0,0);
